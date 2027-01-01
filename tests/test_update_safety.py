"""Exercise the real updater function against local disposable git repositories."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


def git(cwd, *args):
    return subprocess.run(["git", "-c", "core.hooksPath=/dev/null", *args], cwd=cwd,
                          check=True, text=True, capture_output=True).stdout.strip()


class UpdateSafety(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="omen-update-test-")
        self.root = Path(self.tmp.name)
        self.origin = self.root / "origin"
        git(self.root, "init", "--bare", "-b", "main", str(self.origin))
        self.work = self.root / "work"
        git(self.root, "clone", str(self.origin), str(self.work))
        self.configure(self.work)
        (self.work / "src/omen-space-daemon").mkdir(parents=True)
        (self.work / "src/omen-space-daemon/Cargo.toml").write_text("initial manifest\n")
        (self.work / "Cargo.toml").write_text("fixture\n")
        (self.work / "Cargo.lock").write_text("initial lock\n")
        (self.work / "setup.sh").write_text("#!/bin/bash\nprintf 'fixture reexec only\\n'\n")
        git(self.work, "add", ".")
        git(self.work, "commit", "-m", "fixture base")
        git(self.work, "push", "origin", "main")
        setup_text = (ROOT / "setup.sh").read_text()
        verify_fn = re.search(r"(?ms)^verify_expected_commit\(\) \{.*?^\}", setup_text)
        prep_fn = re.search(r"(?ms)^prepare_update_repo\(\) \{.*?^\}", setup_text).group(0)
        self.function = ((verify_fn.group(0) + "\n") if verify_fn else "") + prep_fn

    def tearDown(self):
        self.tmp.cleanup()

    def configure(self, repo):
        git(repo, "config", "user.name", "Fixture")
        git(repo, "config", "user.email", "fixture@example.invalid")

    def invoke(self, extra_env=None, args=""):
        script = 'set -e\nSCRIPT_DIR="$PWD"\nOMEN_UPDATER_UI=1\nOMEN_POST_PULL=0\nemit_step() { :; }\n'
        env = {**os.environ, "GIT_TERMINAL_PROMPT": "0", **(extra_env or {})}
        return subprocess.run(["bash", "-s"],
                              input=script + self.function + f"\nprepare_update_repo {args}\n",
                              cwd=self.work, text=True, capture_output=True,
                              env=env)

    def remote_commit(self):
        other = self.root / "other"
        git(self.root, "clone", str(self.origin), str(other))
        self.configure(other)
        (other / "remote-work").write_text("upstream\n")
        git(other, "add", ".")
        git(other, "commit", "-m", "remote change")
        git(other, "push", "origin", "main")

    def test_gui_update_preserves_dirty_manifest_and_lock(self):
        for name in ["Cargo.lock", "src/omen-space-daemon/Cargo.toml"]:
            (self.work / name).write_text("uncommitted local work\n")
        head = git(self.work, "rev-parse", "HEAD")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Local source changes", result.stderr)
        self.assertEqual(git(self.work, "rev-parse", "HEAD"), head)
        self.assertEqual((self.work / "Cargo.lock").read_text(), "uncommitted local work\n")
        self.assertEqual((self.work / "src/omen-space-daemon/Cargo.toml").read_text(), "uncommitted local work\n")

    def test_diverged_gui_update_keeps_local_commit(self):
        self.remote_commit()
        (self.work / "local-work").write_text("keep me\n")
        git(self.work, "add", ".")
        git(self.work, "commit", "-m", "local contribution")
        head = git(self.work, "rev-parse", "HEAD")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("diverges", result.stderr)
        self.assertEqual(git(self.work, "rev-parse", "HEAD"), head)
        self.assertEqual((self.work / "local-work").read_text(), "keep me\n")

    def test_clean_fast_forward_still_reexecutes_updated_script(self):
        self.remote_commit()
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("fixture reexec only", result.stdout)
        self.assertTrue((self.work / "remote-work").exists())

    def test_driver_failure_stops_installation(self):
        driver = self.root / "driver"
        driver.mkdir()
        stub = driver / "setup.sh"
        stub.write_text("#!/bin/sh\nexit 7\n")
        stub.chmod(0o755)
        source = (ROOT / "setup.sh").read_text()
        line = next(line.strip() for line in source.splitlines() if line.strip().startswith("./setup.sh install"))
        result = subprocess.run(["bash", "-c", "set -e\n" + line + "\nprintf 'unexpected success'\n"],
                                cwd=driver, capture_output=True, text=True)
        self.assertEqual(result.returncode, 7)
        self.assertNotIn("unexpected success", result.stdout)

    def test_stable_update_checks_out_release_tag_and_preserves_local_tags(self):
        self.remote_commit()
        other = self.root / "tagger"
        git(self.root, "clone", str(self.origin), str(other))
        self.configure(other)
        git(other, "tag", "v2.6.4")
        git(other, "tag", "v9.9.9-rc1")
        git(other, "push", "origin", "v2.6.4", "v9.9.9-rc1")

        # Local contributor tag must not be deleted or overwritten by stable fetch.
        git(self.work, "tag", "local-contrib")
        result = self.invoke(extra_env={"OMEN_UPDATE_CHANNEL": "stable"})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(git(self.work, "rev-parse", "HEAD"), git(other, "rev-parse", "v2.6.4^{commit}"))
        self.assertIn("local-contrib", git(self.work, "tag", "--list").splitlines())

    def test_canary_update_after_diverged_local_commit_keeps_local_commit(self):
        self.remote_commit()
        (self.work / "local-work").write_text("keep me\n")
        git(self.work, "add", ".")
        git(self.work, "commit", "-m", "local contribution")
        head = git(self.work, "rev-parse", "HEAD")
        result = self.invoke(extra_env={"OMEN_UPDATE_CHANNEL": "canary"})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("diverges", result.stderr)
        self.assertEqual(git(self.work, "rev-parse", "HEAD"), head)

    def test_do_build_isolates_user_cargo_home(self):
        setup_text = (ROOT / "setup.sh").read_text()
        ver_fn = re.search(r"(?ms)^rustc_version_meets_min\(\) \{.*?^\}", setup_text).group(0)
        min_fn = re.search(r"(?ms)^rustc_meets_min_version\(\) \{.*?^\}", setup_text).group(0)
        do_build = re.search(r"(?ms)^do_build\(\) \{.*?^\}", setup_text).group(0)

        fake_home = self.root / "user_home"
        fake_bin = fake_home / ".cargo/bin"
        fake_bin.mkdir(parents=True)
        user_log = self.root / "user_log"
        root_log = self.root / "root_log"
        for name in ("cargo", "rustc"):
            p = fake_bin / name
            p.write_text(f"#!/bin/bash\necho \"DIRECT_{name}\" >> '{user_log}'\necho 'rustc 1.90.0'\n")
            p.chmod(0o755)

        root_bin = self.root / "root_bin"
        root_bin.mkdir()
        (root_bin / "cargo").write_text(
            f"#!/bin/bash\n"
            f"echo \"ROOT_CARGO:$CARGO_HOME\" >> '{root_log}'\n"
            f"echo \"ROOT_PATH:$PATH\" >> '{root_log}'\n"
            f"echo \"ROOT_WRAPPER:${{RUSTC_WRAPPER:-}}:${{CARGO_BUILD_RUSTC_WRAPPER:-}}:${{CARGO_TARGET_DIR:-}}\" >> '{root_log}'\n"
        )
        (root_bin / "cargo").chmod(0o755)
        (root_bin / "rustc").write_text("#!/bin/bash\necho 'rustc 1.90.0'\n")
        (root_bin / "rustc").chmod(0o755)

        harness = (
            "set -euo pipefail\n"
            f"SCRIPT_DIR='{self.work}'\n"
            "SUDO_USER=alice\n"
            "emit_step() { :; }\n"
            "command() {\n"
            "  if [[ \"$1\" == -v && \"$2\" == zypper ]]; then return 1; fi\n"
            "  if [[ \"$1\" == -v && ( \"$2\" == cargo || \"$2\" == rustc ) ]]; then echo \"__ROOT_BIN__/$2\"; return 0; fi\n"
            "  builtin command \"$@\"\n"
            "}\n"
            "cargo() { \"__ROOT_BIN__/cargo\" \"$@\"; }\n"
            f"getent() {{ echo 'alice:x:1000:1000::{fake_home}:/bin/bash'; }}\n"
            "id() { echo 1000; }\n"
            "stat() { echo \"$FAKE_SCRIPT_UID\"; }\n"
            "is_root_trusted_repo() { return \"$FAKE_TRUSTED\"; }\n"
            f"run_as_install_user() {{ echo \"AS_USER:$*\" >> '{user_log}'; if [[ \"$*\" == *\"--version\"* ]]; then echo 'rustc 1.90.0'; fi; }}\n"
            + ver_fn + "\n" + min_fn + "\n" + do_build + "\n"
            f"export PATH='{fake_bin}:{root_bin}':/usr/bin:/bin\n"
            "do_build\n"
        ).replace("__ROOT_BIN__", str(root_bin))

        # Case 1: root-owned checkout ignores SUDO_USER's .cargo, strips PATH, and unsets wrapper vars.
        r1 = subprocess.run(
            ["bash", "-s"],
            input=harness,
            text=True,
            capture_output=True,
            env={
                **os.environ,
                "FAKE_SCRIPT_UID": "0",
                "FAKE_TRUSTED": "0",
                "RUSTC_WRAPPER": "/tmp/evil",
                "CARGO_BUILD_RUSTC_WRAPPER": "/tmp/evil2",
                "CARGO_TARGET_DIR": "/tmp/evil-target",
            },
        )
        self.assertEqual(r1.returncode, 0, r1.stderr)
        self.assertFalse(user_log.exists(), user_log.read_text() if user_log.exists() else "")
        root_out = root_log.read_text()
        self.assertIn("ROOT_CARGO:/root/.cargo", root_out)
        self.assertNotIn(str(fake_bin), root_out)
        self.assertIn("ROOT_WRAPPER:::", root_out)

        # Case 2: user-owned checkout runs rustc and cargo via run_as_install_user and preserves allowlisted env.
        root_log.unlink()
        r2 = subprocess.run(
            ["bash", "-s"],
            input=harness,
            text=True,
            capture_output=True,
            env={
                **os.environ,
                "FAKE_SCRIPT_UID": "1000",
                "FAKE_TRUSTED": "1",
                "HTTPS_PROXY": "http://127.0.0.1:7890",
                "PKG_CONFIG_PATH": "/opt/pkg/lib/pkgconfig",
                "UNRELATED_SECRET": "must-not-pass",
            },
        )
        self.assertEqual(r2.returncode, 0, r2.stderr)
        logged = user_log.read_text()
        self.assertNotIn("DIRECT_", logged)
        self.assertIn("AS_USER:env CARGO_HOME=", logged)
        self.assertIn("HTTPS_PROXY=http://127.0.0.1:7890", logged)
        self.assertIn("PKG_CONFIG_PATH=/opt/pkg/lib/pkgconfig", logged)
        self.assertNotIn("UNRELATED_SECRET", logged)
        self.assertIn("cargo build --release", logged)
        self.assertFalse(root_log.exists())

    def test_rustc_version_meets_min_rejects_non_numeric_quietly(self):
        setup_text = (ROOT / "setup.sh").read_text()
        ver_fn = re.search(r"(?ms)^rustc_version_meets_min\(\) \{.*?^\}", setup_text).group(0)
        r = subprocess.run(
            ["bash", "-s"],
            input=ver_fn + "\nrustc_version_meets_min 'error: no default toolchain'\n",
            text=True,
            capture_output=True,
        )
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.stderr, "")


    def test_prepare_update_repo_disables_git_hooks(self):
        self.remote_commit()
        marker = self.root / "hook_ran"
        for hook_name in ("post-checkout", "post-merge"):
            hook = self.work / ".git/hooks" / hook_name
            hook.write_text(f"#!/bin/bash\necho {hook_name} >> '{marker}'\n")
            hook.chmod(0o755)
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(marker.exists(), marker.read_text() if marker.exists() else "")

    def test_do_repair_driver_rejects_untrusted_script_dir(self):
        setup_text = (ROOT / "setup.sh").read_text()
        repair_fn = re.search(r"(?ms)^do_repair_driver\(\) \{.*?^\}", setup_text).group(0)
        driver_dir = self.work / "driver"
        driver_dir.mkdir()
        marker = self.root / "driver_ran"
        stub = driver_dir / "setup.sh"
        stub.write_text(f"#!/bin/bash\necho RAN > '{marker}'\n")
        stub.chmod(0o755)
        script = (
            "set -euo pipefail\n"
            f"SCRIPT_DIR='{self.work}'\n"
            "require_booted_kernel() { :; }\n"
            "emit_step() { :; }\n"
            "service_restart_daemon() { :; }\n"
            "is_root_trusted_repo() { return 1; }\n"
            + repair_fn + "\ndo_repair_driver\n"
        )
        result = subprocess.run(["bash", "-s"], input=script, text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(marker.exists(), "untrusted driver/setup.sh executed")

    def test_prepare_update_repo_skips_untrusted_script_dir_when_root(self):
        setup_text = (ROOT / "setup.sh").read_text()
        self.assertIn("is_root_trusted_repo \"$SCRIPT_DIR\"", setup_text)
        prep_fn = re.search(r"(?ms)^prepare_update_repo\(\) \{.*?^\}", setup_text).group(0)
        self.assertIn("-c core.hooksPath=/dev/null", prep_fn.split('if [ -d ".git" ]')[1])


if __name__ == "__main__":
    unittest.main()
