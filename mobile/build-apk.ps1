<#
    Builds the Android app on Windows.

        cd mobile
        .\build-apk.ps1              # for a phone
        .\build-apk.ps1 -Emulator    # for the emulator on this computer

    No administrator needed. Tauri puts the compiled library into the Android
    project with a symbolic link, which Windows only allows with Developer
    Mode on. This script copies the library instead and lets Gradle do the
    rest, so no Windows setting has to change.
#>
param([switch]$Emulator)

$ErrorActionPreference = 'Stop'

function Step($text) { Write-Host "`n==> $text" -ForegroundColor Cyan }
function Ok($text)   { Write-Host "    $text" -ForegroundColor Green }

# ---------------------------------------------------------------- toolchain
Step 'Checking the Android tools'

$sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
if (-not (Test-Path $sdk)) { throw "The Android SDK is not at $sdk. Install Android Studio, or the command line tools." }

$ndk = Get-ChildItem (Join-Path $sdk 'ndk') -Directory -ErrorAction SilentlyContinue |
       Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $ndk) { throw "There is no NDK in $sdk\ndk. Add one in Android Studio: SDK Manager, SDK Tools, NDK." }

$jdk = @($env:JAVA_HOME, "$env:ProgramFiles\Android\Android Studio\jbr") +
       @(Get-ChildItem "$env:ProgramFiles\Java" -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | ForEach-Object FullName) |
       Where-Object { $_ -and (Test-Path (Join-Path $_ 'bin\javac.exe')) } | Select-Object -First 1
if (-not $jdk) { throw 'No Java was found. Android Studio brings its own, or install JDK 17 or newer.' }

$env:JAVA_HOME        = $jdk
$env:ANDROID_HOME     = $sdk
$env:ANDROID_SDK_ROOT = $sdk
$env:NDK_HOME         = $ndk.FullName
$env:ANDROID_NDK_ROOT = $ndk.FullName
# Crates with C code look for the NDK's clang by name.
$env:PATH = "$(Join-Path $ndk.FullName 'toolchains\llvm\prebuilt\windows-x86_64\bin');$env:PATH"

Ok "SDK   $sdk"
Ok "NDK   $($ndk.Name)"
Ok "Java  $jdk"

$arch = if ($Emulator) { @{ tauri = 'x86_64'; rust = 'x86_64-linux-android'; abi = 'x86_64'; task = 'X86_64' } }
        else           { @{ tauri = 'aarch64'; rust = 'aarch64-linux-android'; abi = 'arm64-v8a'; task = 'Arm64' } }

if ((rustup target list --installed) -notcontains $arch.rust) { rustup target add $arch.rust }

# ------------------------------------------------------------------ project
Set-Location $PSScriptRoot

if (-not (Test-Path 'node_modules')) {
    Step 'Installing packages'
    npm install
}
if (-not (Test-Path 'src-tauri\gen\android')) {
    Step 'Making the Android project'
    npx tauri android init
}
node prepare-android.mjs
if ($LASTEXITCODE) { throw 'The Android project could not be prepared.' }

# -------------------------------------------------------------------- build
Step 'Compiling the app (several minutes the first time)'
$library = "src-tauri\target\$($arch.rust)\debug\libdevdeck_remote_lib.so"
$before = if (Test-Path $library) { (Get-Item $library).LastWriteTime } else { [datetime]::MinValue }
# Without Developer Mode this stops at the link, after the library is made.
$ErrorActionPreference = 'Continue'
npx tauri android build --apk --debug --target $arch.tauri
$linked = $LASTEXITCODE -eq 0
$ErrorActionPreference = 'Stop'

if (-not $linked) {
    if (-not (Test-Path $library) -or (Get-Item $library).LastWriteTime -lt $before) { throw 'The library did not compile. The reason is above.' }
    Step 'Packing it'
    $to = "src-tauri\gen\android\app\src\main\jniLibs\$($arch.abi)"
    New-Item -ItemType Directory -Force $to | Out-Null
    Copy-Item $library $to -Force
    Push-Location 'src-tauri\gen\android'
    # Nothing of Gradle's is left running afterwards.
    .\gradlew.bat "assemble$($arch.task)Debug" -x "rustBuild$($arch.task)Debug" --no-daemon "-Pkotlin.compiler.execution.strategy=in-process" --console=plain -q
    $failed = $LASTEXITCODE
    Pop-Location
    if ($failed) { throw 'Gradle could not pack the app. The reason is above.' }
}

# ------------------------------------------------------------------- result
Step 'Done'
$apk = Get-ChildItem 'src-tauri\gen\android\app\build\outputs\apk' -Recurse -Filter *.apk |
       Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $apk) { throw 'The build finished but made no APK.' }
Ok ("{0}  ({1:N1} MB)" -f $apk.FullName, ($apk.Length / 1MB))
Write-Host "`nPut it on a connected phone with:  adb install -r `"$($apk.FullName)`"" -ForegroundColor Gray
Write-Host 'This build is signed for testing only.' -ForegroundColor Gray
