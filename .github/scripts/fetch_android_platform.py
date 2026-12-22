#!/usr/bin/env python3
"""Fetch an Android SDK platform package straight from Google's repository XML.

Usage: fetch_android_platform.py <api> <sdk-root>
Writes the extracted platform into <sdk-root>/platforms/android-<api>.
Emits GitHub Actions ::error annotations for visibility.
"""
import re
import os
import sys
import urllib.request
import zipfile
import tempfile

REPO = "https://dl.google.com/android/repository/repository2-3.xml"


def annotate(msg):
    print(f"::error::{msg}")


def main():
    api = sys.argv[1]
    sdk_root = sys.argv[2]
    target = os.path.join(sdk_root, "platforms", f"android-{api}")

    xml = urllib.request.urlopen(REPO, timeout=120).read().decode("utf-8", "replace")
    paths = re.findall(r'<remotePackage path="(platforms;android-[^"]*)"', xml)
    annotate(f"platform packages: {', '.join(p for p in paths if f'android-{api}' in p) or 'none'}")

    block = re.search(
        rf'<remotePackage path="platforms;android-{api}">(.*?)</remotePackage>',
        xml,
        re.S,
    )
    if not block:
        annotate(f"no remotePackage block for platforms;android-{api}")
        sys.exit(1)
    url_match = re.search(r"<complete>.*?<url>([^<]+)</url>", block.group(1), re.S)
    if not url_match:
        # Some entries nest the archive deeper; grab the first zip url in the block.
        url_match = re.search(r"<url>([^<]*\.zip)</url>", block.group(1))
    if not url_match:
        annotate("no archive url inside the package block")
        sys.exit(1)
    url = url_match.group(1)
    annotate(f"archive: {url}")

    tmp = tempfile.mktemp(suffix=".zip")
    urllib.request.urlretrieve(f"https://dl.google.com/android/repository/{url}", tmp)
    os.makedirs(os.path.join(sdk_root, "platforms"), exist_ok=True)
    with zipfile.ZipFile(tmp) as zf:
        zf.extractall(os.path.join(sdk_root, "platforms"))
    if os.path.isdir(target):
        annotate(f"installed: {target}")
    else:
        entries = os.listdir(os.path.join(sdk_root, "platforms"))
        # The zip may extract to a differently named dir; rename to android-<api>.
        candidates = [e for e in entries if f"android-{api}" in e]
        if candidates:
            os.rename(os.path.join(sdk_root, "platforms", candidates[0]), target)
            annotate(f"installed via rename: {candidates[0]} -> android-{api}")
        else:
            annotate(f"extracted dirs {entries} do not include android-{api}")
            sys.exit(1)


if __name__ == "__main__":
    main()
