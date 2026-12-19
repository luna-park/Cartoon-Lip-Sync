# Run from a source checkout. Portable builds already contain both models.
[CmdletBinding()]
param([string]$Destination = (Join-Path $PSScriptRoot '..\models'))

$ErrorActionPreference = 'Stop'
$models = @(
    @{
        Name = 'offline.onnx'
        Url = 'https://huggingface.co/Lumonopolis/lipsync-2d/resolve/ab2160dd6fbb0886c6adee1d1fae6ef0d524ca8f/onnx/lipsync_student_offline_fp32.onnx'
        Hash = '68d62f6a738ec41ce09b5caeed7fe947ef01bc45d328641f696266c22a38952f'
    }
    @{
        Name = 'silero-vad-6.3-sequence.onnx'
        Url = 'https://raw.githubusercontent.com/snakers4/silero-vad/63d4a2a7bfce8cd9bb39ed8fa0afcb5236d73e01/src/silero_vad/data/silero_vad_16k_sequence.onnx'
        Hash = 'b8918bcf4e9e13870dd43a6eda22ab4faaa0afcb22b9c7cd6bc85900d30cffca'
    }
)
New-Item -ItemType Directory -Force -Path $Destination | Out-Null
foreach ($model in $models) {
    $target = Join-Path $Destination $model.Name
    if (Test-Path -LiteralPath $target) {
        if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $model.Hash) {
            throw "Existing file has an unexpected checksum, left unchanged: $target"
        }
    } else {
        $temp = Join-Path $Destination ([IO.Path]::GetRandomFileName())
        try {
            curl.exe --fail --location --retry 2 --silent --show-error --output $temp $model.Url
            if ($LASTEXITCODE) { throw "Download failed: $($model.Name)" }
            if ((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $model.Hash) {
                throw "Download failed checksum verification: $($model.Name)"
            }
            Move-Item -LiteralPath $temp -Destination $target
        } finally {
            if (Test-Path -LiteralPath $temp -PathType Leaf) { Remove-Item -LiteralPath $temp }
        }
    }
    Write-Output "Verified $($model.Name)"
}
