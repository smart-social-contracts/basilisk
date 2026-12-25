"""
Shared pytest fixtures for the Basilisk CDK shell, filesystem and guards tests.

These tests run against a deployed canister — they are integration tests,
not unit tests. This is intentional: mocks won't catch real issues with
Candid encoding, memfs edge cases, or timer callbacks.

They use the shell_test canister of tests/test_canister on a local network.
From the repository root (tests/README.md has the details):

    export ICP_PROJECT_ROOT=$PWD/tests/test_canister   # icp finds its network here
    icp network start -d
    icp deploy shell_test
    export BASILISK_TEST_CANISTER=$(icp canister status shell_test --id-only)
    PYTHONPATH=. pytest tests/test_shell.py -v

Configuration (environment variables):
    BASILISK_TEST_CANISTER  — canister ID (no default: the tests skip without it)
    BASILISK_TEST_NETWORK   — network (default: local)
"""

import os
import subprocess
import sys

import pytest

# ---------------------------------------------------------------------------
# Add basilisk package to path
# ---------------------------------------------------------------------------
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from basilisk.shell import canister_exec


# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------

DEFAULT_NETWORK = "local"


def _get_canister():
    return os.environ.get("BASILISK_TEST_CANISTER")


def _get_network():
    return os.environ.get("BASILISK_TEST_NETWORK", DEFAULT_NETWORK)


# ---------------------------------------------------------------------------
# Fixtures
# ---------------------------------------------------------------------------

@pytest.fixture(scope="session")
def canister():
    """Canister ID for all tests."""
    canister_id = _get_canister()
    if not canister_id:
        pytest.skip("BASILISK_TEST_CANISTER is not set: deploy tests/test_canister (see tests/README.md)")
    return canister_id


@pytest.fixture(scope="session")
def network():
    """Network for all tests."""
    return _get_network()


@pytest.fixture(scope="session")
def icp_available():
    """Check that icp-cli is installed and accessible."""
    try:
        r = subprocess.run(["icp", "--version"], capture_output=True, text=True)
        assert r.returncode == 0, "icp-cli not found"
        return True
    except FileNotFoundError:
        pytest.skip("icp-cli not installed")


@pytest.fixture(scope="session")
def canister_reachable(canister, network, icp_available):
    """Verify the canister is reachable before running tests."""
    result = canister_exec("print('ping')", canister, network)
    if "error" in result.lower() or "Error" in result:
        pytest.skip(f"Canister {canister} not reachable on {network}: {result}")
    assert result.strip() == "ping", f"Unexpected ping response: {result!r}"
    return True


def exec_on_canister(code, canister=None, network=None):
    """Helper: execute code on the canister and return stripped output."""
    c = canister or _get_canister()
    n = network or _get_network()
    return canister_exec(code, c, n).strip()
