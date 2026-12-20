# 构建 Windows 版本（NSIS 安装包与 .exe）。需在 Windows 10/11 x64 上运行。
# 前置：Rust（MSVC 工具链 + Visual Studio Build Tools）、Node.js 20+、pnpm、CMake、LLVM（设置 LIBCLANG_PATH）、
#       cargo install tauri-cli --version "^2"
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

if (-not $env:LIBCLANG_PATH) {
  Write-Host "提示：未设置 LIBCLANG_PATH。本机离线语音（whisper-rs）需要 LLVM 的 libclang.dll，例如：`$env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin'"
}

pnpm install
cargo tauri build

Write-Host ""
Write-Host "构建完成，产物位于："
Write-Host "  src-tauri\target\release\bundle\nsis\"
Write-Host "  src-tauri\target\release\qingluo.exe（产品名：轻落）"
Write-Host ""
Write-Host "请按 docs\windows-manual-checklist.md 在实机上完成手工验收。"
