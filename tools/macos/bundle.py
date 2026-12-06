#!/usr/bin/env python3
"""Build a native, locally signed macOS app without changing installed copies.

This post-build tool owns bundle metadata and resources, not distribution signing
or notarization. It requires Python 3.9+, Cargo and Apple's command-line tools.
Output must be a new .app path: rebuilding never deletes an installed bundle or
changes its permissions, registration, user settings or running process.
"""

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[2]
BUNDLE_IDENTIFIER = "org.LiveSplit.LiveSplitOne"
MINIMUM_MACOS = "13.0"
APP_NAME = "LiveSplit One"
# Include each standard iconset representation, including Retina variants. The
# build rasterizes the SVG at the largest required size (512 points at 2x).
ICON_SIZES = (16, 32, 128, 256, 512)
# Separate XML and JSON layouts so Finder advertises the actual file formats.
DOCUMENT_TYPES = (
    ("org.livesplit.splits", "lss", "public.xml"),
    ("org.livesplit.layout", "lsl", "public.xml"),
    ("org.livesplit.one.layout", "ls1l", "public.json"),
)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def information(version, executable, languages):
    """Describe the bundle independently of the build host or output directory."""
    return {
        "CFBundleIdentifier": BUNDLE_IDENTIFIER,
        "CFBundleName": APP_NAME,
        "CFBundleDisplayName": APP_NAME,
        "CFBundleExecutable": executable,
        "CFBundlePackageType": "APPL",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "CFBundleIconFile": "AppIcon.icns",
        "CFBundleDevelopmentRegion": "en",
        "CFBundleLocalizations": languages,
        "LSMinimumSystemVersion": MINIMUM_MACOS,
        "LSApplicationCategoryType": "public.app-category.utilities",
        "NSHighResolutionCapable": True,
        "CFBundleDocumentTypes": [
            {
                # These identifiers are also InfoPlist.strings lookup keys. The
                # translated descriptions match the application's file filters.
                "CFBundleTypeName": identifier,
                "CFBundleTypeRole": "Editor",
                "LSHandlerRank": "Alternate",
                "LSItemContentTypes": [identifier],
            }
            for identifier, _, _ in DOCUMENT_TYPES
        ],
        "UTExportedTypeDeclarations": [
            {
                "UTTypeIdentifier": identifier,
                "UTTypeDescription": identifier,
                "UTTypeConformsTo": [conformance],
                "UTTypeTagSpecification": {"public.filename-extension": [extension]},
            }
            for identifier, extension, conformance in DOCUMENT_TYPES
        ],
    }


def verify_deployment_target(binary):
    """Reject a misleading minimum when native code linked for a newer system."""
    result = run("xcrun", "vtool", "-show-build", str(binary), capture_output=True, text=True)
    versions = re.findall(r"^\s*minos\s+(\d+(?:\.\d+)*)\s*$", result.stdout, re.MULTILINE)
    if not versions:
        raise ValueError("Cannot determine the executable's macOS deployment target")

    # vtool may print 13.0 or 13.0.0; omitted patch components mean zero.
    minimum = tuple(map(int, (MINIMUM_MACOS.split(".") + ["0", "0"])[:3]))
    for version in versions:
        components = tuple(map(int, (version.split(".") + ["0", "0"])[:3]))
        if components > minimum:
            raise ValueError(f"Executable requires macOS {version}, above {MINIMUM_MACOS}")


def build_executable(profile, env, package_id):
    """Use Cargo's actual artifact path, including configured target triples."""
    result = subprocess.run(
        ["cargo", "build", "--locked", "--bin", "LiveSplitOne", "--profile", profile,
         "--message-format=json-render-diagnostics"],
        cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True,
    )
    executable = None
    icon = None
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-message":
            rendered = message["message"].get("rendered")
            if rendered:
                print(rendered, file=sys.stderr, end="")
        elif message.get("package_id") != package_id:
            continue
        elif message["reason"] == "build-script-executed":
            # Cargo reports the matching OUT_DIR even on a cached build and
            # when the caller configures a custom target directory or triple.
            icon = Path(message["out_dir"]) / "app-icon.png"
        elif (message["reason"] == "compiler-artifact"
              and message["target"]["name"] == "LiveSplitOne"
              and message.get("executable")):
            executable = Path(message["executable"])

    result.check_returncode()
    if executable is None:
        raise ValueError("Cargo did not report the application executable")
    if icon is None or not icon.is_file():
        raise ValueError("Cargo did not provide the generated application icon")
    return executable, icon


def write_bundle(binary, icon, output, version, localizations, signing_identity="-"):
    """Publish a complete bundle once; partial failures only remove staging data."""
    if output.suffix != ".app":
        raise ValueError("Output must have the .app extension")
    if output.exists() or output.is_symlink():
        raise FileExistsError(f"Output already exists; choose a new path: {output}")

    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".livesplit-bundle-", dir=output.parent) as staging:
        bundle = Path(staging) / output.name
        contents = bundle / "Contents"
        executable = contents / "MacOS" / binary.name
        resources = contents / "Resources"
        executable.parent.mkdir(parents=True)
        resources.mkdir()
        shutil.copy2(binary, executable)
        executable.chmod(0o755)

        languages = sorted(path.stem for path in localizations.glob("*.lproj"))
        if "en" not in languages:
            raise ValueError("Bundle resources must contain the development language")

        for language in languages:
            shutil.copytree(localizations / f"{language}.lproj", resources / f"{language}.lproj")

        with (contents / "Info.plist").open("wb") as file:
            plistlib.dump(information(version, binary.name, languages), file)

        iconset = Path(staging) / "AppIcon.iconset"
        iconset.mkdir()
        for size in ICON_SIZES:
            for scale, suffix in ((1, ""), (2, "@2x")):
                pixels = str(size * scale)
                run("sips", "-z", pixels, pixels, str(icon),
                    "--out", str(iconset / f"icon_{size}x{size}{suffix}.png"),
                    stdout=subprocess.DEVNULL)

        run("iconutil", "-c", "icns", str(iconset), "-o", str(resources / "AppIcon.icns"))
        run("plutil", "-lint", str(contents / "Info.plist"))
        # A persistent signer lets macOS recognize later builds for Input Monitoring.
        # Ad-hoc signing still seals the bundle on machines without a signing key.
        run("codesign", "--force", "--sign", signing_identity, str(bundle))
        run("codesign", "--verify", "--strict", str(bundle))
        bundle.rename(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("dev", "release"), default="release")
    parser.add_argument("--sign", default="-", metavar="IDENTITY",
                        help="Keychain signing identity name or certificate fingerprint (default: ad hoc)")
    parser.add_argument("--output", type=Path, help="New .app path; defaults to Cargo's target directory")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Bundle creation requires macOS and Apple's command-line tools")

    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1",
                              cwd=ROOT, capture_output=True, text=True).stdout)
    package = next(package for package in metadata["packages"] if package["name"] == "LiveSplitOne")
    profile_directory = "debug" if args.profile == "dev" else "release"
    target = Path(metadata["target_directory"])
    output = (args.output or target / "bundle" / profile_directory / f"{APP_NAME}.app").absolute()
    if output.exists() or output.is_symlink():
        raise FileExistsError(f"Output already exists; choose a new path: {output}")

    env = os.environ.copy()
    # Set the deployment target during compilation as well as in Info.plist.
    # Merely changing the plist cannot make newer linked APIs run on macOS 13.
    env["MACOSX_DEPLOYMENT_TARGET"] = MINIMUM_MACOS
    binary, icon = build_executable(args.profile, env, package["id"])
    verify_deployment_target(binary)
    write_bundle(binary, icon, output, package["version"], ROOT / "packaging/macos", args.sign)
    print(output)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Cannot create macOS bundle: {error}")
