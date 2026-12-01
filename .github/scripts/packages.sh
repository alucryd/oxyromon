#!/bin/sh
# Writes the Homebrew formula and the Scoop manifest of a release into a
# checkout of alucryd/homebrew-tap, which serves as both tap and bucket.
# Usage: packages.sh <tag> <tap directory>
set -eu

tag=$1
tap=$2
version=${tag#v}
url=https://github.com/alucryd/oxyromon/releases/download/$tag
windows_zip=oxyromon.x86_64-windows-gnullvm.zip
file=$(mktemp)
trap 'rm -f "$file"' EXIT

# Hashes a downloaded file rather than a pipe: sh has no pipefail, and a failed
# download would otherwise give the hash of nothing.
sha() {
    curl -fsSL "$url/$1" -o "$file"
    sha256sum "$file" | cut -d ' ' -f 1
}

macos_arm=$(sha oxyromon.aarch64-apple-darwin.tar.xz)
macos_intel=$(sha oxyromon.x86_64-apple-darwin.tar.xz)
linux_arm=$(sha oxyromon.aarch64-linux-musl.tar.xz)
linux_intel=$(sha oxyromon.x86_64-linux-musl.tar.xz)
windows=$(sha "$windows_zip")

mkdir -p "$tap/Formula" "$tap/bucket"

cat >"$tap/Formula/oxyromon.rb" <<EOF
class Oxyromon < Formula
  desc "Rusty ROM OrgaNizer"
  homepage "https://github.com/alucryd/oxyromon"
  version "$version"
  license "GPL-3.0-or-later"

  on_macos do
    on_arm do
      url "$url/oxyromon.aarch64-apple-darwin.tar.xz"
      sha256 "$macos_arm"
    end
    on_intel do
      url "$url/oxyromon.x86_64-apple-darwin.tar.xz"
      sha256 "$macos_intel"
    end
  end

  on_linux do
    on_arm do
      url "$url/oxyromon.aarch64-linux-musl.tar.xz"
      sha256 "$linux_arm"
    end
    on_intel do
      url "$url/oxyromon.x86_64-linux-musl.tar.xz"
      sha256 "$linux_intel"
    end
  end

  def install
    bin.install "oxyromon"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/oxyromon --version")
  end
end
EOF

cat >"$tap/bucket/oxyromon.json" <<EOF
{
    "version": "$version",
    "description": "Rusty ROM OrgaNizer",
    "homepage": "https://github.com/alucryd/oxyromon",
    "license": "GPL-3.0-or-later",
    "architecture": {
        "64bit": {
            "url": "$url/$windows_zip",
            "hash": "$windows"
        }
    },
    "bin": "oxyromon.exe",
    "checkver": "github",
    "autoupdate": {
        "architecture": {
            "64bit": {
                "url": "https://github.com/alucryd/oxyromon/releases/download/\$version/$windows_zip"
            }
        }
    }
}
EOF
