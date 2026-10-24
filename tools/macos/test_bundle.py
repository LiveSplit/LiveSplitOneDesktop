"""Windowless bundle checks; native assembly is verified on a Mac separately."""

from pathlib import Path
import plistlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import bundle


class BundleTests(unittest.TestCase):
    def test_finder_types_keep_all_supported_extensions_and_formats(self):
        info = plistlib.loads(plistlib.dumps(bundle.information("0.1.0", "LiveSplitOne", ["en", "ko"])))
        declarations = info["UTExportedTypeDeclarations"]
        self.assertEqual(
            [(entry["UTTypeTagSpecification"]["public.filename-extension"], entry["UTTypeConformsTo"])
             for entry in declarations],
            [(["lss"], ["public.xml"]), (["lsl"], ["public.xml"]), (["ls1l"], ["public.json"])],
        )
        self.assertEqual(
            [entry["LSItemContentTypes"][0] for entry in info["CFBundleDocumentTypes"]],
            [entry["UTTypeIdentifier"] for entry in declarations],
        )
        self.assertTrue(all(entry["LSHandlerRank"] == "Alternate" for entry in info["CFBundleDocumentTypes"]))

    def test_existing_bundle_is_never_modified(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "Existing.app"
            output.mkdir()
            marker = output / "user-file"
            marker.write_bytes(b"preserve me")

            with self.assertRaises(FileExistsError):
                bundle.write_bundle(Path("missing-binary"), Path("missing-icon"), output, "0.1.0", Path("missing-resources"))

            self.assertEqual(marker.read_bytes(), b"preserve me")

    def test_linked_minimum_must_not_exceed_advertised_minimum(self):
        for version in ("11.0", "13.0", "13.0.0"):
            result = subprocess.CompletedProcess([], 0, stdout=f"    minos {version}\n")
            with self.subTest(version=version), patch.object(bundle, "run", return_value=result):
                bundle.verify_deployment_target(Path("executable"))

        for output in ("    minos 13.1\n", "    minos 14.0\n", "no native build command"):
            result = subprocess.CompletedProcess([], 0, stdout=output)
            with self.subTest(output=output), patch.object(bundle, "run", return_value=result):
                with self.assertRaises(ValueError):
                    bundle.verify_deployment_target(Path("executable"))


if __name__ == "__main__":
    unittest.main()
