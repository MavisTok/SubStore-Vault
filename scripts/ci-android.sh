#!/usr/bin/env bash
set -euo pipefail

# Use the hosted runner's SDK tools. The legacy "tools" package is retired.
ndk=27.2.12479018
tools=36.0.0
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" \
  "ndk;$ndk" "platforms;android-36" "build-tools;$tools"
export NDK_HOME="$ANDROID_HOME/ndk/$ndk"
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
mkdir -p dist
apk_dir=apps/tauri-client/gen/android/app/build/outputs/apk

# Both variants must use the same keystore in this job.
corepack pnpm --filter tauri-client tauri android build --ci --apk --split-per-abi --target aarch64
cp "$apk_dir"/arm64/release/*.apk dist/SubStore-Vault-android-arm64.apk
corepack pnpm --filter tauri-client tauri android build --ci --apk
cp "$apk_dir"/universal/release/*.apk dist/SubStore-Vault-android-universal.apk

for apk in dist/*.apk; do
  "$ANDROID_HOME/build-tools/$tools/apksigner" verify "$apk"
  unzip -Z1 "$apk" | awk -F/ '/^lib\/.*\.so$/ {print $2}' | sort -u > "$RUNNER_TEMP/abis"
  if [[ $apk == *-arm64.apk ]]; then
    expected=(arm64-v8a)
  else
    expected=(arm64-v8a armeabi-v7a x86 x86_64)
  fi
  printf '%s\n' "${expected[@]}" | diff -u - "$RUNNER_TEMP/abis"
done
