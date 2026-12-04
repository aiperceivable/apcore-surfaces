"""Signed identity fixtures for the shared delegation and MCP wire tests."""

import time
from typing import Any

import jwt

ISSUER = "https://issuer.example"
_KEY = "scope-enabled-test-verifier-32-bytes"
_AUDIENCE = "audience.example"


def delegated_authenticator(auth_adapter):
    return auth_adapter.JWTAuthenticator(
        _KEY,
        issuer=ISSUER,
        audience=_AUDIENCE,
        delegated_claims=auth_adapter.DelegatedClaims(scp_claim="scp", actor_roles_claim="roles"),
    )


def delegated_token(**claims: Any) -> str:
    return jwt.encode(
        {"iss": ISSUER, "sub": "subject", "aud": _AUDIENCE, "exp": time.time() + 120, **claims},
        _KEY,
        algorithm="HS256",
    )
