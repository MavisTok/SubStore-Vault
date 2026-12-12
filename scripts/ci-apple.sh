#!/usr/bin/env bash
set -euo pipefail

platform=${1:?expected macos, ios or ios-simulator}
test "$(uname -m)" = arm64
xcodebuild -version
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

case "$platform" in
  macos)
    corepack pnpm --filter tauri-client tauri build --ci --bundles app
    app="SubStore Vault.app"
    ditto --norsrc "target/release/bundle/macos/$app" "$stage/$app"
    codesign --force --sign - "$stage/$app"
    codesign --verify --deep --strict "$stage/$app"
    ln -s /Applications "$stage/Applications"
    dmg=dist/SubStore-Vault-macOS-arm64.dmg
    hdiutil create -volname "SubStore Vault" -srcfolder "$stage" -format UDZO "$dmg"
    hdiutil verify "$dmg"
    ;;
  ios|ios-simulator)
    export HOMEBREW_NO_AUTO_UPDATE=1
    command -v xcodegen || brew install xcodegen
    command -v pod || brew install cocoapods
    command -v idevice_id || brew install libimobiledevice
    if [[ $platform == ios ]]; then
      rustup target add aarch64-apple-ios
      args=(--target aarch64 --no-sign)
      sdk=iphoneos
    else
      rustup target add aarch64-apple-ios-sim
      args=(--target aarch64-sim)
      sdk=iphonesimulator
    fi
    corepack pnpm --filter tauri-client tauri ios build --ci --archive-only "${args[@]}"
    app="apps/tauri-client/gen/apple/build/tauri-client_iOS.xcarchive/Products/Applications/SubStore Vault.app"
    test "$(plutil -extract DTPlatformName raw "$app/Info.plist")" = "$sdk"
    if [[ $platform == ios ]]; then
      mkdir "$stage/Payload"
      ditto --norsrc "$app" "$stage/Payload/SubStore Vault.app"
      output=dist/SubStore-Vault-iPhone-unsigned.ipa
      ditto -c -k --keepParent --norsrc "$stage/Payload" "$output"
    else
      ditto --norsrc "$app" "$stage/SubStore Vault.app"
      app="$stage/SubStore Vault.app"
      codesign --verify --deep --strict "$app"
      output=dist/SubStore-Vault-iOS-Simulator-arm64.zip
      ditto -c -k --keepParent --norsrc "$app" "$output"
    fi
    unzip -tq "$output"
    ;;
  *) exit 2 ;;
esac
