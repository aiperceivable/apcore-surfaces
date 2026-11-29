import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import {
  DeviceAuthClient,
  DeviceAuthConfig,
  DeviceAuthConfigError,
  DeviceAuthError,
  DeviceCodeGrant,
  FileTokenStore,
  TokenSet,
  type DeviceAuthorization,
  type GrantContext,
  type TokenStore,
} from "apcore-toolkit";
import type { Command } from "commander";
import { ConfigResolver } from "../config.js";
import { EXIT_CODES } from "../errors.js";
import { exitWith } from "../exit.js";
import { getKeytar } from "./config-encryptor.js";

const KEYRING_SERVICE = "apcore-cli-device-auth";

class KeyringTokenStore implements TokenStore {
  private account(key: string): string {
    return createHash("sha256").update(key).digest("hex");
  }

  private async keyring() {
    const keytar = await getKeytar();
    if (!keytar) {
      throw new DeviceAuthError("OS keyring is unavailable. Configure auth.device.token_storage to use a file.");
    }
    return keytar;
  }

  async load(key: string): Promise<TokenSet | null> {
    const keyring = await this.keyring();
    const raw = await keyring.getPassword(KEYRING_SERVICE, this.account(key));
    return raw === null ? null : TokenSet.fromRecord(JSON.parse(raw));
  }

  async save(key: string, tokens: TokenSet): Promise<void> {
    const keyring = await this.keyring();
    const record = tokens.toRecord();
    await keyring.setPassword(KEYRING_SERVICE, this.account(key), JSON.stringify({
      access_token: record.accessToken,
      token_type: record.tokenType,
      expires_at: record.expiresAt,
      refresh_token: record.refreshToken,
      scope: record.scope,
      obtained_at: record.obtainedAt,
    }));
  }

  async clear(key: string): Promise<void> {
    const keyring = await this.keyring();
    await keyring.deletePassword(KEYRING_SERVICE, this.account(key));
  }
}

function safeUrl(value: string): URL | null {
  if (!/^https?:\/\//iu.test(value) || /[\x00-\x20\x7f\\]/u.test(value)) return null;
  try {
    const url = new URL(value);
    if (!url.hostname || url.username || url.password) return null;
    if (url.protocol === "https:" || (
      url.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname)
    )) return url;
  } catch {
    // The provider or configuration supplied a malformed URL.
  }
  return null;
}

class InteractiveDeviceCodeGrant extends DeviceCodeGrant {
  override async requestDeviceCode(context: GrantContext): Promise<DeviceAuthorization> {
    const code = await super.requestDeviceCode(context);
    if (!safeUrl(code.verificationUri) || !code.userCode.trim() || /\p{C}/u.test(code.userCode)) {
      throw new DeviceAuthConfigError("The provider returned unsafe device login instructions.");
    }
    return code;
  }
}

export async function createDeviceAuthClient(config: ConfigResolver): Promise<DeviceAuthClient | null> {
  const settings = config.resolveObject("auth.device");
  if (settings === null || settings === undefined) return null;
  if (typeof settings !== "object" || Array.isArray(settings)) {
    throw new DeviceAuthConfigError("auth.device must be a mapping.");
  }
  const values = settings as Record<string, unknown>;
  const readText = (key: string): string | undefined => {
    const value = values[key];
    if (value === null || value === undefined) return undefined;
    if (typeof value !== "string" || value.trim() === "") {
      throw new DeviceAuthConfigError(`auth.device.${key} must be a non-empty string.`);
    }
    return value;
  };
  const readUrl = (key: string): string | undefined => {
    const value = readText(key);
    if (value !== undefined && !safeUrl(value)) {
      throw new DeviceAuthConfigError(`auth.device.${key} must be an HTTPS URL (or HTTP on loopback).`);
    }
    return value;
  };
  const clientId = readText("client_id");
  if (!clientId) throw new DeviceAuthConfigError("auth.device.client_id is required.");
  const scope = Object.hasOwn(values, "scope") ? values.scope : [];
  if (!Array.isArray(scope) || scope.some((value) => typeof value !== "string")) {
    throw new DeviceAuthConfigError("auth.device.scope must be a list of strings.");
  }
  const storage = readText("token_storage") ?? "keyring";
  if (storage !== "keyring" && storage !== "file") {
    throw new DeviceAuthConfigError("auth.device.token_storage must be 'keyring' or 'file'.");
  }
  let deviceConfig = new DeviceAuthConfig({
    clientId,
    issuer: readUrl("issuer"),
    deviceAuthorizationEndpoint: readUrl("device_authorization_endpoint"),
    tokenEndpoint: readUrl("token_endpoint"),
    scope,
    httpTimeoutMs: 30_000,
    fetchImpl: (input, init) => fetch(input, { ...init, redirect: "error" }),
  });
  if (!deviceConfig.deviceAuthorizationEndpoint || !deviceConfig.tokenEndpoint) {
    deviceConfig = await deviceConfig.discover();
    if (!deviceConfig.deviceAuthorizationEndpoint || !deviceConfig.tokenEndpoint ||
        !safeUrl(deviceConfig.deviceAuthorizationEndpoint) || !safeUrl(deviceConfig.tokenEndpoint)) {
      throw new DeviceAuthConfigError("Discovery did not return usable device authorization and token endpoints.");
    }
  }
  return new DeviceAuthClient(deviceConfig, {
    store: storage === "file" ? new FileTokenStore() : new KeyringTokenStore(),
    grant: new InteractiveDeviceCodeGrant(),
  });
}

function openBrowser(url: string): void {
  const [program, ...args] = process.platform === "darwin"
    ? ["open", url]
    : process.platform === "win32"
      ? ["rundll32.exe", "url.dll,FileProtocolHandler", url]
      : ["xdg-open", url];
  const browser = spawn(program, args, { detached: true, stdio: "ignore" });
  browser.once("error", () => { /* Manual instructions are already visible. */ });
  browser.unref();
}

export function registerLoginCommand(apcli: Command): void {
  apcli.command("login")
    .description("Sign in using the configured device authorization provider.")
    .option("--no-browser", "Print the verification address without opening a browser.")
    .action(async (options: { browser: boolean }) => {
      try {
        const client = await createDeviceAuthClient(new ConfigResolver());
        if (!client) {
          throw new DeviceAuthConfigError("Set auth.device in apcore.yaml before running apcli login.");
        }
        await client.login({
          onUserCode: ({ verificationUri, verificationUriComplete, userCode, expiresIn }) => {
            const url = safeUrl(verificationUri);
            if (!url) return;
            process.stderr.write(`Open ${verificationUri} and enter code ${userCode} (expires in ${expiresIn}s).\n`);
            if (options.browser && url.protocol === "https:") {
              const complete = verificationUriComplete ? safeUrl(verificationUriComplete) : null;
              openBrowser(complete?.origin === url.origin ? complete.href : url.href);
            }
          },
          onPoll: ({ attempt }) => {
            if (attempt === 1) process.stderr.write("Waiting for approval in your browser…\n");
          },
          timeoutSeconds: 900,
        });
      } catch (error) {
        if (error instanceof DeviceAuthConfigError) {
          process.stderr.write("Device login configuration error. Check auth.device in apcore.yaml.\n");
          exitWith(EXIT_CODES.CONFIG_INVALID);
          return;
        }
        process.stderr.write("Device login failed. Check the provider and credential store.\n");
        exitWith(EXIT_CODES.ACL_DENIED);
        return;
      }
      process.stderr.write("Signed in.\n");
    });
}
