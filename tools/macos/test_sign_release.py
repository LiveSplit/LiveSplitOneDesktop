"""Verify that different release downloads satisfy the same macOS code requirement.

The test uses disposable app bundles and a test certificate. It never launches
the fixtures or requests a privacy grant.
"""

import base64
import hashlib
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest

import bundle


@unittest.skipUnless(sys.platform == "darwin", "requires Apple's signing and archive tools")
class ReleaseSigningTests(unittest.TestCase):
    def test_updated_download_satisfies_first_downloads_designated_requirement(self):
        signer = Path(__file__).with_name("sign_release.sh").resolve()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def run(*args, **kwargs):
                return subprocess.run(args, cwd=root, check=True, stdout=subprocess.PIPE, **kwargs).stdout

            # Use Apple's OpenSSL so the PKCS#12 fixture uses algorithms the
            # system keychain importer supports on the minimum runner image.
            openssl = "/usr/bin/openssl"
            run(openssl, "req", "-new", "-x509", "-batch", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-subj", "/CN=LiveSplit One Signing Test", "-addext", "basicConstraints=critical,CA:FALSE",
                "-addext", "keyUsage=critical,digitalSignature", "-addext", "extendedKeyUsage=critical,codeSigning",
                "-keyout", "test.key", "-out", "test.pem", stderr=subprocess.DEVNULL)
            certificate = run(openssl, "x509", "-in", "test.pem", "-outform", "DER")
            p12 = run(openssl, "pkcs12", "-export", "-in", "test.pem", "-inkey", "test.key", "-passout", "pass:test")
            env = dict(os.environ, MACOS_SIGNING_CERT_SHA1=hashlib.sha1(certificate).hexdigest().upper(),
                       MACOS_SIGNING_P12=base64.b64encode(p12).decode(), MACOS_SIGNING_P12_PASSWORD="test")

            app = root / "LiveSplit One.app"
            executable = app / "Contents/MacOS/LiveSplitOne"
            executable.parent.mkdir(parents=True)
            first_requirement = None
            original_keychains = run("security", "list-keychains", "-d", "user")
            for version, binary in (("1", "/usr/bin/true"), ("2", "/usr/bin/false")):
                shutil.copyfile(binary, executable)
                executable.chmod(0o755)
                with (app / "Contents/Info.plist").open("wb") as file:
                    plistlib.dump(bundle.information(version, executable.name, ["en"]), file)
                run("codesign", "--force", "--sign", "-", app)
                archive = root / f"{version}.zip"
                run("ditto", "-c", "-k", "--keepParent", app, archive)
                run("bash", signer, archive, env=env)
                self.assertEqual(run("security", "list-keychains", "-d", "user"), original_keychains)

                download = root / version
                run("ditto", "-x", "-k", archive, download)
                installed = download / app.name
                if first_requirement is None:
                    requirement = run("codesign", "-d", "-r-", installed, stderr=subprocess.STDOUT).decode()
                    first_requirement = next(line.removeprefix("designated => ") for line in requirement.splitlines()
                                             if line.startswith("designated => "))
                    self.assertIn(env["MACOS_SIGNING_CERT_SHA1"].lower(), first_requirement.lower())
                run("codesign", "--verify", "--strict", "-R=" + first_requirement, installed)
