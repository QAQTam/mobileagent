param(
    [string]$OhosNativeSdk = $(if ($env:OHOS_NATIVE_SDK) { $env:OHOS_NATIVE_SDK } else { "C:\Users\QAQTam\Downloads\command-line-tools\sdk\default\openharmony\native" }),
    [ValidateSet("debug", "release")]
    [string]$Profile = "release"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$LlvmBin = Join-Path $OhosNativeSdk "llvm\bin"
$Sysroot = Join-Path $OhosNativeSdk "sysroot"
$ClangExe = Join-Path $LlvmBin "clang.exe"
$ArExe = Join-Path $LlvmBin "llvm-ar.exe"
$StripExe = Join-Path $LlvmBin "llvm-strip.exe"
$ReadElfExe = Join-Path $LlvmBin "llvm-readelf.exe"
$NmExe = Join-Path $LlvmBin "llvm-nm.exe"
$CmakeExe = Join-Path $OhosNativeSdk "build-tools\cmake\bin\cmake.exe"
$NinjaExe = Join-Path $OhosNativeSdk "build-tools\cmake\bin\ninja.exe"
$ToolchainFile = Join-Path $OhosNativeSdk "build\cmake\ohos.toolchain.cmake"

foreach ($required in @($ClangExe, $ArExe, $StripExe, $ReadElfExe, $NmExe, $CmakeExe, $NinjaExe, $ToolchainFile, $Sysroot)) {
    if (-not (Test-Path $required)) {
        throw "Required OHOS SDK tool/path missing: $required"
    }
}

Write-Host "==> Cross-compiling Rust crate 'agent-ffi' for aarch64-unknown-linux-ohos ($Profile)"
$sysrootPosix = $Sysroot -replace '\\', '/'
$env:PATH = "$(Split-Path -Parent $CmakeExe);$LlvmBin;$env:PATH"
$env:CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER = $ClangExe
$env:CC_aarch64_unknown_linux_ohos = $ClangExe
$env:CXX_aarch64_unknown_linux_ohos = (Join-Path $LlvmBin "clang++.exe")
$env:AR_aarch64_unknown_linux_ohos = $ArExe
$env:CFLAGS_aarch64_unknown_linux_ohos = "--target=aarch64-linux-ohos --sysroot=$sysrootPosix"
$env:CXXFLAGS_aarch64_unknown_linux_ohos = "--target=aarch64-linux-ohos --sysroot=$sysrootPosix"
$env:CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_RUSTFLAGS = "-C link-arg=--target=aarch64-linux-ohos -C link-arg=--sysroot=$sysrootPosix"
$env:CMAKE_GENERATOR = "Ninja"
$env:CMAKE_MAKE_PROGRAM = ($NinjaExe -replace '\\', '/')
$env:CMAKE_TOOLCHAIN_FILE_aarch64_unknown_linux_ohos = ($ToolchainFile -replace '\\', '/')
$env:CMAKE_TOOLCHAIN_FILE = ($ToolchainFile -replace '\\', '/')
$env:OHOS_ARCH = "arm64-v8a"
$env:OHOS_STL = "c++_static"

$cargoArgs = @("build", "-p", "agent-ffi", "--target", "aarch64-unknown-linux-ohos")
if ($Profile -eq "release") {
    $cargoArgs += "--release"
}
Push-Location $RepoRoot
try {
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

$StaticLib = Join-Path $RepoRoot "target\aarch64-unknown-linux-ohos\$Profile\libagent_ffi.a"
if (-not (Test-Path $StaticLib)) {
    throw "Expected static library not found: $StaticLib"
}

$CppSrcDir = Join-Path $RepoRoot "apps\harmonyos\entry\src\main\cpp"
$BuildDir = Join-Path $RepoRoot "build\ohos-napi-arm64-$Profile"
$CmakeBuildType = if ($Profile -eq "release") { "Release" } else { "Debug" }

Write-Host "==> Configuring and building libmobileagent_napi.so via OHOS CMake"
& $CmakeExe -S $CppSrcDir -B $BuildDir -G Ninja `
    "-DCMAKE_MAKE_PROGRAM=$NinjaExe" `
    "-DCMAKE_TOOLCHAIN_FILE=$ToolchainFile" `
    "-DOHOS_ARCH=arm64-v8a" `
    "-DOHOS_STL=c++_static" `
    "-DCMAKE_BUILD_TYPE=$CmakeBuildType" `
    "-DAGENT_FFI_LIB=$($StaticLib -replace '\\','/')"
if ($LASTEXITCODE -ne 0) {
    throw "cmake configure failed with exit code $LASTEXITCODE"
}

& $CmakeExe --build $BuildDir
if ($LASTEXITCODE -ne 0) {
    throw "cmake build failed with exit code $LASTEXITCODE"
}

$SharedLib = Join-Path $BuildDir "libmobileagent_napi.so"
if (-not (Test-Path $SharedLib)) {
    throw "Expected shared library not found: $SharedLib"
}

if ($Profile -eq "release") {
    & $StripExe --strip-unneeded $SharedLib
    if ($LASTEXITCODE -ne 0) {
        throw "llvm-strip failed with exit code $LASTEXITCODE"
    }
}

$SizeKB = [math]::Round((Get-Item $SharedLib).Length / 1KB, 1)
Write-Host "==> Built $SharedLib ($SizeKB KB)"

Write-Host "==> Checking NEEDED dynamic dependencies"
$needed = & $ReadElfExe -d $SharedLib | Select-String "NEEDED"
$needed | ForEach-Object { Write-Host "    $_" }

Write-Host "==> Checking exported dynamic symbols"
$exports = & $NmExe -D --defined-only $SharedLib
if ($exports) {
    $exports | ForEach-Object { Write-Host "    $_" }
} else {
    Write-Host "    (no exported global symbols - module registers via .init_array constructor)"
}

Write-Host "==> Checking .init_array section (for napi_module_register constructor)"
& $ReadElfExe -S $SharedLib | Select-String "init_array" | ForEach-Object { Write-Host "    $_" }

$HapLibDir = Join-Path $RepoRoot "apps\harmonyos\entry\libs\arm64-v8a"
New-Item -ItemType Directory -Force -Path $HapLibDir | Out-Null
$HapLib = Join-Path $HapLibDir "libmobileagent_napi.so"
Copy-Item -Force $SharedLib $HapLib
Write-Host "==> Copied N-API library to $HapLib"
