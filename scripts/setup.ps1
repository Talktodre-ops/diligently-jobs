# One-time setup for local development (Windows PowerShell).
#
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
#
# Creates backend\.env from the example if it does not exist yet, and the
# folder local emails are written to. Safe to re-run: it never overwrites an
# existing .env. The Docker images bring Tectonic, Postgres and the bucket.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$envFile = Join-Path $root 'backend\.env'

if (Test-Path $envFile) {
  Write-Host 'keep    backend\.env (already exists)'
} else {
  Copy-Item (Join-Path $root 'backend\.env.example') $envFile
  Write-Host 'created backend\.env'
}
New-Item -ItemType Directory -Force -Path (Join-Path $root 'backend\.outbox') | Out-Null

Write-Host ''
Write-Host 'Next:'
Write-Host '  1. Put your Anthropic key in backend\.env as ANTHROPIC_API_KEY'
Write-Host '     (and optionally TAVILY_API_KEY for company research).'
Write-Host '  2. just up        (or: docker compose up -d)'
Write-Host '  3. just seed you@example.com "a long enough password"'
Write-Host '  4. Open http://localhost:5190'
