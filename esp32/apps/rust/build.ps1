$ErrorActionPreference = 'Stop'
$targetDir = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\target\native-rust-apps'))
Push-Location $PSScriptRoot
try {
    cargo build --workspace --release --target riscv32imac-unknown-none-elf --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw 'Rust app build failed' }
    $image = Join-Path $targetDir 'rust-counter.eapp'
    Copy-Item -LiteralPath (Join-Path $targetDir 'riscv32imac-unknown-none-elf\release\rust-counter') -Destination $image
    Write-Output "Rust app: $image"
} finally {
    Pop-Location
}
