"""Check MCPedge reporting status, or enable it explicitly after publication."""
import argparse
import json
import subprocess
import sys

REPO = "Techietal/mcpedge-cli"
ROOT = "repos/" + REPO
REPORTING = ROOT + "/private-vulnerability-reporting"


def api(path, method="GET"):
    result = subprocess.run(
        ["gh", "api", "--hostname", "github.com", "--method", method, path],
        check=True, capture_output=True, text=True,
    )
    return json.loads(result.stdout) if method == "GET" else None


def check(enable=False, request=api):
    repo = request(ROOT)
    if repo.get("full_name") != REPO:
        raise ValueError("Repository identity mismatch")
    if repo.get("visibility") != "public" or repo.get("private") is not False:
        print("Repository is not confirmed public. No changes made. Use the beta inviter.")
        return 2
    state = request(REPORTING).get("enabled")
    if state is True:
        print("GitHub private vulnerability reporting is enabled.")
        return 0
    if state is not False:
        raise ValueError("Unknown reporting status")
    if not enable:
        print("Reporting is disabled. No changes made.")
        return 1
    if repo.get("permissions", {}).get("admin") is not True:
        raise ValueError("Repository administration permission required")
    request(REPORTING, "PUT")
    if request(REPORTING).get("enabled") is not True:
        raise ValueError("Could not confirm activation")
    print("GitHub private vulnerability reporting enabled and verified.")
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--enable", action="store_true", help="Enable on the public repository only")
    try:
        sys.exit(check(parser.parse_args().enable))
    except (OSError, subprocess.CalledProcessError, ValueError, AttributeError) as error:
        print("Reporting could not be verified. Check GitHub access and settings.",
              type(error).__name__, file=sys.stderr)
        sys.exit(2)
