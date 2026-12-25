# Contributing to Basilisk

Thanks for your interest in contributing! Here's how to get started.

## Development Setup

```bash
git clone https://github.com/smart-social-contracts/basilisk.git
cd basilisk
pip install -e ".[test]"
```

## Running Tests

### Local integration tests (requires icp-cli)

```bash
# Install icp-cli: curl --proto '=https' --tlsv1.2 -LsSf https://github.com/dfinity/icp-cli/releases/latest/download/icp-cli-installer.sh | sh
icp network start --clean -d

# Build all example WASMs (slow, ~minutes first time)
python scripts/build_all_wasms.py

# Run tests
BASILISK_PREBUILT_WASMS=1 pytest tests/integration/ -v
```

### IC tests (shell, filesystem, guards) on a local network

```bash
export ICP_PROJECT_ROOT=$PWD/tests/test_canister
icp network start -d
icp deploy shell_test
export BASILISK_TEST_CANISTER=$(icp canister status shell_test --id-only)
PYTHONPATH=. pytest tests/test_shell.py -v
```

See [tests/README.md](tests/README.md) for full details on the test suite architecture.

## Submitting Changes

1. Fork the repo and create a feature branch
2. Make your changes — keep PRs focused and small
3. Ensure tests pass (CI runs automatically on PRs)
4. Open a pull request against `main`

## Reporting Issues

Open an [issue](https://github.com/smart-social-contracts/basilisk/issues) with:
- What you expected vs what happened
- Steps to reproduce
- Basilisk version (`basilisk --version`)

## Code Style

- Follow the existing code style in each file
- Python code should work with Python 3.10+

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
