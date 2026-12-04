/**
 * Tests for discovery commands (list, describe, exec, validate).
 */

import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { Command } from "commander";
import {
  registerListCommand,
  registerDescribeCommand,
  registerExecCommand,
  registerValidateCommand,
} from "../../src/cli/discovery.js";
import type { Executor, ModuleDescriptor, Registry } from "../../src/cli/cli.js";

function makeRegistry(modules: ModuleDescriptor[]): Registry {
  return {
    list: () => modules.map((m: ModuleDescriptor) => m.moduleId),
    getDefinition: (id: string) => modules.find((m) => m.moduleId === id) ?? null,
  };
}

function makeMod(
  moduleId: string,
  desc: string,
  tags: string[] = [],
): ModuleDescriptor {
  return { moduleId, name: moduleId, description: desc, tags };
}

function makeExecutor(overrides: Partial<Executor> = {}): Executor {
  return {
    call: vi.fn(async () => ({ ok: true })),
    ...overrides,
  } as Executor;
}

// Legacy registerDiscoveryCommands tests removed in FE-13 create-cli-integration.
// The per-subcommand registrar tests below provide full behavioral coverage.

// ---------------------------------------------------------------------------
// Per-subcommand registrars (FE-13 discovery-split)
// ---------------------------------------------------------------------------

describe("registerListCommand()", () => {
  let output: string;

  beforeEach(() => {
    output = "";
    vi.spyOn(process.stdout, "write").mockImplementation(
      (chunk: string | Uint8Array) => {
        output += typeof chunk === "string" ? chunk : chunk.toString();
        return true;
      },
    );
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("attaches 'list' to the passed-in group, not root", () => {
    const root = new Command("root");
    const apcliGroup = new Command("apcli");
    root.addCommand(apcliGroup);
    registerListCommand(apcliGroup, makeRegistry([]));

    const groupNames = apcliGroup.commands.map((c) => c.name());
    expect(groupNames).toContain("list");

    const rootNames = root.commands.filter((c) => c.name() !== "apcli").map((c) => c.name());
    expect(rootNames).not.toContain("list");
  });

  it("lists modules from the registry", () => {
    const apcliGroup = new Command("apcli");
    const mods = [makeMod("math.add", "Add", ["math"]), makeMod("text.upper", "Upper", ["text"])];
    registerListCommand(apcliGroup, makeRegistry(mods));
    apcliGroup.parse(["list", "--format", "json"], { from: "user" });
    const parsed = JSON.parse(output);
    expect(parsed).toHaveLength(2);
    expect(parsed.map((p: { id: string }) => p.id).sort()).toEqual(["math.add", "text.upper"]);
  });

  it("filters by tag (parity)", () => {
    const apcliGroup = new Command("apcli");
    const mods = [
      makeMod("math.add", "Add", ["math"]),
      makeMod("text.upper", "Upper", ["text"]),
    ];
    registerListCommand(apcliGroup, makeRegistry(mods));
    apcliGroup.parse(["list", "--tag", "math", "--format", "json"], { from: "user" });
    const parsed = JSON.parse(output);
    expect(parsed).toHaveLength(1);
    expect(parsed[0].id).toBe("math.add");
  });
});

describe("registerDescribeCommand()", () => {
  let output: string;

  beforeEach(() => {
    output = "";
    vi.spyOn(process.stdout, "write").mockImplementation(
      (chunk: string | Uint8Array) => {
        output += typeof chunk === "string" ? chunk : chunk.toString();
        return true;
      },
    );
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("attaches 'describe' to the passed-in group, not root", () => {
    const root = new Command("root");
    const apcliGroup = new Command("apcli");
    root.addCommand(apcliGroup);
    registerDescribeCommand(apcliGroup, makeRegistry([]));

    const groupNames = apcliGroup.commands.map((c) => c.name());
    expect(groupNames).toContain("describe");

    const rootNames = root.commands.filter((c) => c.name() !== "apcli").map((c) => c.name());
    expect(rootNames).not.toContain("describe");
  });

  it("describes a module (parity)", () => {
    const apcliGroup = new Command("apcli");
    const mods = [makeMod("math.add", "Add two numbers", ["math"])];
    registerDescribeCommand(apcliGroup, makeRegistry(mods));
    apcliGroup.parse(["describe", "math.add", "--format", "json"], { from: "user" });
    const parsed = JSON.parse(output);
    expect(parsed.id).toBe("math.add");
  });

  it("exits 44 when module not found", () => {
    const apcliGroup = new Command("apcli");
    registerDescribeCommand(apcliGroup, makeRegistry([]));
    const exitSpy = vi.spyOn(process, "exit").mockImplementation(() => {
      throw new Error("exit");
    });
    expect(() =>
      apcliGroup.parse(["describe", "nonexistent"], { from: "user" }),
    ).toThrow("exit");
    expect(exitSpy).toHaveBeenCalledWith(44);
  });
});

describe("registerExecCommand()", () => {
  let output: string;

  beforeEach(() => {
    output = "";
    vi.spyOn(process.stdout, "write").mockImplementation(
      (chunk: string | Uint8Array) => {
        output += typeof chunk === "string" ? chunk : chunk.toString();
        return true;
      },
    );
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("attaches 'exec' to the passed-in group, not root", () => {
    const root = new Command("root");
    const apcliGroup = new Command("apcli");
    root.addCommand(apcliGroup);
    const executor = makeExecutor();
    registerExecCommand(apcliGroup, makeRegistry([]), executor);

    const groupNames = apcliGroup.commands.map((c) => c.name());
    expect(groupNames).toContain("exec");

    const rootNames = root.commands.filter((c) => c.name() !== "apcli").map((c) => c.name());
    expect(rootNames).not.toContain("exec");
  });

  it("calls executor.call with the passed module id", async () => {
    const apcliGroup = new Command("apcli");
    const mods = [makeMod("my.mod", "My module")];
    const execFn = vi.fn(async () => ({ result: 42 }));
    const executor = makeExecutor({ call: execFn });
    registerExecCommand(apcliGroup, makeRegistry(mods), executor);

    await apcliGroup.parseAsync(["exec", "my.mod", "--format", "json"], { from: "user" });

    expect(execFn).toHaveBeenCalledTimes(1);
    expect(execFn.mock.calls[0][0]).toBe("my.mod");
  });

  it("formats the executor result through output.ts (json)", async () => {
    const apcliGroup = new Command("apcli");
    const mods = [makeMod("my.mod", "My module")];
    const execFn = vi.fn(async () => ({ result: 42 }));
    const executor = makeExecutor({ call: execFn });
    registerExecCommand(apcliGroup, makeRegistry(mods), executor);

    await apcliGroup.parseAsync(["exec", "my.mod", "--format", "json"], { from: "user" });

    const parsed = JSON.parse(output);
    expect(parsed).toEqual({ result: 42 });
  });

  it("passes parsed --input JSON to executor", async () => {
    const apcliGroup = new Command("apcli");
    const mods = [makeMod("my.mod", "My module")];
    const execFn = vi.fn(async () => ({ ok: true }));
    const executor = makeExecutor({ call: execFn });
    registerExecCommand(apcliGroup, makeRegistry(mods), executor);

    await apcliGroup.parseAsync(
      ["exec", "my.mod", "--input", '{"foo":"bar"}', "--format", "json"],
      { from: "user" },
    );

    expect(execFn.mock.calls[0][1]).toEqual({ foo: "bar" });
  });

  it("exits 44 when module not found", async () => {
    const apcliGroup = new Command("apcli");
    const executor = makeExecutor();
    registerExecCommand(apcliGroup, makeRegistry([]), executor);
    const exitSpy = vi.spyOn(process, "exit").mockImplementation(() => {
      throw new Error("exit");
    });

    await expect(
      apcliGroup.parseAsync(["exec", "nonexistent"], { from: "user" }),
    ).rejects.toThrow("exit");
    expect(exitSpy).toHaveBeenCalledWith(44);
  });

  // Review fix #1: apcli exec must gate on checkApproval for modules
  // annotated requires_approval:true, matching buildModuleCommand's dispatch
  // policy. Previously exec called executor.call directly — any module
  // with requires_approval:true invoked via apcli exec executed without an
  // approval prompt and without an audit log entry.
  it("gates on checkApproval when the module requires approval (non-TTY denies)", async () => {
    const apcliGroup = new Command("apcli");
    const mod: ModuleDescriptor = {
      moduleId: "sensitive.op",
      name: "sensitive.op",
      description: "Requires approval",
      annotations: { requires_approval: true },
    };
    const execFn = vi.fn(async () => ({ ok: true }));
    const executor = makeExecutor({ call: execFn });
    registerExecCommand(apcliGroup, makeRegistry([mod]), executor);
    const exitSpy = vi.spyOn(process, "exit").mockImplementation(() => {
      throw new Error("exit");
    });
    const origIsTTY = process.stdin.isTTY;
    Object.defineProperty(process.stdin, "isTTY", { value: false, configurable: true });
    try {
      await expect(
        apcliGroup.parseAsync(["exec", "sensitive.op"], { from: "user" }),
      ).rejects.toThrow("exit");
      expect(execFn).not.toHaveBeenCalled();
      expect(exitSpy).toHaveBeenCalledWith(46);
    } finally {
      Object.defineProperty(process.stdin, "isTTY", { value: origIsTTY, configurable: true });
    }
  });

  it("--yes bypasses approval and calls executor.call", async () => {
    const apcliGroup = new Command("apcli");
    const mod: ModuleDescriptor = {
      moduleId: "sensitive.op",
      name: "sensitive.op",
      description: "Requires approval",
      annotations: { requires_approval: true },
    };
    const execFn = vi.fn(async () => ({ ok: true }));
    const executor = makeExecutor({ call: execFn });
    registerExecCommand(apcliGroup, makeRegistry([mod]), executor);
    await apcliGroup.parseAsync(["exec", "sensitive.op", "--yes", "--format", "json"], {
      from: "user",
    });
    expect(execFn).toHaveBeenCalledTimes(1);
  });

  it("emits audit log entries on success", async () => {
    const { setAuditLogger } = await import("../../src/cli/security/audit.js");
    const logExecution = vi.fn();
    setAuditLogger({ logExecution } as unknown as Parameters<typeof setAuditLogger>[0]);
    try {
      const apcliGroup = new Command("apcli");
      const mod = makeMod("my.mod", "My module");
      const execFn = vi.fn(async () => ({ result: 42 }));
      const executor = makeExecutor({ call: execFn });
      registerExecCommand(apcliGroup, makeRegistry([mod]), executor);
      await apcliGroup.parseAsync(["exec", "my.mod", "--format", "json"], { from: "user" });
      expect(logExecution).toHaveBeenCalledTimes(1);
      expect(logExecution.mock.calls[0][0]).toBe("my.mod");
      expect(logExecution.mock.calls[0][2]).toBe("success");
    } finally {
      setAuditLogger(null);
    }
  });

  it("emits audit log entries on error", async () => {
    const { setAuditLogger } = await import("../../src/cli/security/audit.js");
    const logExecution = vi.fn();
    setAuditLogger({ logExecution } as unknown as Parameters<typeof setAuditLogger>[0]);
    const exitSpy = vi.spyOn(process, "exit").mockImplementation(() => {
      throw new Error("exit");
    });
    try {
      const apcliGroup = new Command("apcli");
      const mod = makeMod("my.mod", "My module");
      const execFn = vi.fn(async () => {
        throw Object.assign(new Error("boom"), { code: "MODULE_EXECUTE_ERROR" });
      });
      const executor = makeExecutor({ call: execFn });
      registerExecCommand(apcliGroup, makeRegistry([mod]), executor);
      await expect(
        apcliGroup.parseAsync(["exec", "my.mod", "--format", "json"], { from: "user" }),
      ).rejects.toThrow("exit");
      expect(logExecution).toHaveBeenCalledTimes(1);
      expect(logExecution.mock.calls[0][2]).toBe("error");
      expect(exitSpy).toHaveBeenCalledWith(1);
    } finally {
      setAuditLogger(null);
    }
  });
});

describe("registerValidateCommand() attachment", () => {
  beforeEach(() => {
    vi.spyOn(process.stdout, "write").mockImplementation(() => true);
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("attaches 'validate' to the passed-in group, not root", () => {
    const root = new Command("root");
    const apcliGroup = new Command("apcli");
    root.addCommand(apcliGroup);
    const executor = makeExecutor();
    registerValidateCommand(apcliGroup, makeRegistry([]), executor);

    const groupNames = apcliGroup.commands.map((c) => c.name());
    expect(groupNames).toContain("validate");

    const rootNames = root.commands.filter((c) => c.name() !== "apcli").map((c) => c.name());
    expect(rootNames).not.toContain("validate");
  });

  // Review fix #3: apcli validate must emit an audit-log error entry when
  // executor.validate throws, matching buildModuleCommand's catch-path
  // behavior (main.ts:1151-1159). Previously a throw propagated to Commander
  // with no audit trail entry.
  it("emits audit log entry on validate error", async () => {
    const { setAuditLogger } = await import("../../src/cli/security/audit.js");
    const logExecution = vi.fn();
    setAuditLogger({ logExecution } as unknown as Parameters<typeof setAuditLogger>[0]);
    const exitSpy = vi.spyOn(process, "exit").mockImplementation(() => {
      throw new Error("exit");
    });
    try {
      const apcliGroup = new Command("apcli");
      const mod = makeMod("my.mod", "My module");
      const validateFn = vi.fn(async () => {
        throw Object.assign(new Error("boom"), { code: "MODULE_EXECUTE_ERROR" });
      });
      const executor = makeExecutor({ validate: validateFn });
      registerValidateCommand(apcliGroup, makeRegistry([mod]), executor);
      await expect(
        apcliGroup.parseAsync(["validate", "my.mod", "--format", "json"], { from: "user" }),
      ).rejects.toThrow("exit");
      expect(logExecution).toHaveBeenCalledTimes(1);
      expect(logExecution.mock.calls[0][2]).toBe("error");
    } finally {
      setAuditLogger(null);
    }
  });
});

// ---------------------------------------------------------------------------
// --annotation filter — paginated (apcore 0.19.0 field) parity with Python
// ---------------------------------------------------------------------------

describe("registerListCommand() --annotation paginated (apcore 0.19.0)", () => {
  let output: string;

  beforeEach(() => {
    output = "";
    vi.spyOn(process.stdout, "write").mockImplementation(
      (chunk: string | Uint8Array) => {
        output += typeof chunk === "string" ? chunk : chunk.toString();
        return true;
      },
    );
    vi.spyOn(process.stderr, "write").mockImplementation(() => true);
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("filters modules by the 'paginated' annotation (added in apcore 0.19.0)", () => {
    const apcliGroup = new Command("apcli");
    const paged: ModuleDescriptor = {
      moduleId: "reports.list",
      name: "reports.list",
      description: "Paged report list",
      annotations: { paginated: true },
    };
    const unpaged: ModuleDescriptor = {
      moduleId: "reports.count",
      name: "reports.count",
      description: "Scalar report count",
      annotations: { paginated: false },
    };
    registerListCommand(apcliGroup, makeRegistry([paged, unpaged]));
    apcliGroup.parse(
      ["list", "--format", "json", "-a", "paginated"],
      { from: "user" },
    );
    const parsed = JSON.parse(output);
    expect(parsed.map((m: { id: string }) => m.id)).toEqual(["reports.list"]);
  });
});
