#!/usr/bin/env bash
# Builds target/android/music-player.apk for a phone that takes apps from
# outside a store, signed with the key $APK_KEY names, its password in
# $APK_KEY_PASSWORD, or with one of this machine's own:
#
#   crates/music-player/android/apk.sh            # a phone's
#   crates/music-player/android/apk.sh x86_64     # the emulator's
#
# It needs Rust's target for it (rustup target add aarch64-linux-android),
# a JDK, and the SDK's build tools, platform and NDK at the versions below,
# where $JAVA_HOME and $ANDROID_HOME say, or in the machine's own
# Android folder.
set -euo pipefail

arch=${1:-aarch64}
case $arch in
    aarch64) abi=arm64-v8a ;;
    x86_64) abi=x86_64 ;;
    *) echo "no such phone: $arch" >&2; exit 1 ;;
esac

# AAudio, which cpal plays through, came with 26.
min=26
# From 35 on an app is drawn under the system's bars, and told nothing of
# them without Java of its own.
target_api=34
api=36
tools=36.0.0
ndk=28.2.13676358

root=$(cd "$(dirname "$0")/../../.." && pwd)
here=crates/music-player/android
cd "$root"

case $(uname -s) in
    MINGW* | MSYS*) host=windows-x86_64 cmd=.cmd bat=.bat exe=.exe kept=$(cygpath -m "$LOCALAPPDATA")/Android ;;
    Darwin) host=darwin-x86_64 cmd= bat= exe= kept=$HOME/Library/Android ;;
    *) host=linux-x86_64 cmd= bat= exe= kept=$HOME/Android ;;
esac
sdk=${ANDROID_HOME:-$kept/Sdk}
export JAVA_HOME=${JAVA_HOME:-$kept/jdk-21}
sdk=${sdk//\\//}
tools=$sdk/build-tools/$tools
llvm=$sdk/ndk/$ndk/toolchains/llvm/prebuilt/$host/bin
clang=$llvm/$arch-linux-android$min-clang$cmd
soundfont=${SOUNDFONT:-$HOME/soundfonts/GeneralUser.sf2}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/music-player/Cargo.toml | head -n1)
IFS=. read -r major minor patch <<<"$version"

target=$arch-linux-android
upper=$(tr a-z- A-Z_ <<<"$target")
env "CARGO_TARGET_${upper}_LINKER=$clang" "CC_${target//-/_}=$clang" "AR_${target//-/_}=$llvm/llvm-ar$exe" \
    cargo rustc --release --locked -p music-player --lib --crate-type cdylib --target "$target"

out=target/android
rm -rf "$out/$arch"
mkdir -p "$out/$arch/lib/$abi" "$out/$arch/assets"
cp "target/$target/release/libmusic_player.so" "$out/$arch/lib/$abi/"
cp "$soundfont" "$out/$arch/assets/GeneralUser.sf2"
mkdir -p "$out/$arch/assets/licenses"
cp crates/music-player/fonts/*-OFL.txt "$(dirname "$soundfont")/GeneralUser-LICENSE.txt" "$out/$arch/assets/licenses/"

android=$sdk/platforms/android-$api/android.jar
"$tools/aapt2$exe" compile --dir "$here/res" -o "$out/$arch/res.zip"
"$tools/aapt2$exe" link -o "$out/$arch/bare.apk" -I "$android" "$out/$arch/res.zip" --java "$out/$arch/java" \
    --manifest "$here/AndroidManifest.xml" -A "$out/$arch/assets" \
    --min-sdk-version $min --target-sdk-version $target_api \
    --version-name "$version" --version-code $((major * 10000 + minor * 100 + patch))
"$JAVA_HOME/bin/javac$exe" --release 11 -Xlint:-options -cp "$android" -d "$out/$arch/classes" $(find "$here/java" "$out/$arch/java" -name '*.java')
"$JAVA_HOME/bin/jar$exe" --create --file "$out/$arch/classes.jar" -C "$out/$arch/classes" .
"$tools/d8$bat" --release --min-api $min --lib "$android" --output "$out/$arch" "$out/$arch/classes.jar"
(cd "$out/$arch" && "$JAVA_HOME/bin/jar$exe" --update --no-manifest --file bare.apk "lib/$abi/libmusic_player.so" classes.dex)
"$tools/zipalign$exe" -f -P 16 4 "$out/$arch/bare.apk" "$out/$arch/aligned.apk"

# An app is updated only by one signed with the same key.
key=${APK_KEY:-$out/debug.keystore}
export APK_KEY_PASSWORD=${APK_KEY_PASSWORD:-android}
[ -f "$key" ] || "$JAVA_HOME/bin/keytool$exe" -genkeypair -keystore "$key" -storepass "$APK_KEY_PASSWORD" -alias debug \
    -dname "CN=Android Debug" -keyalg RSA -keysize 2048 -validity 10000
apk=$out/music-player$([ "$arch" = aarch64 ] || echo "-$arch").apk
"$tools/apksigner$bat" sign --ks "$key" --ks-pass env:APK_KEY_PASSWORD --out "$apk" "$out/$arch/aligned.apk"
"$tools/apksigner$bat" verify "$apk"
echo "$apk"
