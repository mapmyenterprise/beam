# Shallow-clones the reference sources into sources/ (gitignored).
# Versions match the installed Archi/jArchi used as test oracle (tools/archi-config.json).
#   powershell -ExecutionPolicy Bypass -File tools\clone-sources.ps1
$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot "..\sources"
New-Item -ItemType Directory -Force $root | Out-Null

$repos = @(
  @{ Name = "archi";   Url = "https://github.com/archimatetool/archi.git";                     Ref = "release_5.10.0" },
  @{ Name = "jarchi";  Url = "https://github.com/archimatetool/archi-scripting-plugin.git";    Ref = "v1.12.0" },
  @{ Name = "coarchi"; Url = "https://github.com/archimatetool/archi-modelrepository-plugin.git"; Ref = $null },
  # GEF Classic + Draw2d as bundled with Archi 5.10 (org.eclipse.gef_3.26.100, draw2d_3.23.100 = tag R_3_29;
  # tag names are release trains, not bundle versions): snapping, zoom, alignment, anchors, painting.
  @{ Name = "gef";     Url = "https://github.com/eclipse-gef/gef-classic.git";                 Ref = "R_3_29" }
)

foreach ($r in $repos) {
  $dest = Join-Path $root $r.Name
  if (Test-Path $dest) { Write-Host "skip $($r.Name) (exists)"; continue }
  $args = @("clone", "--quiet", "--depth", "1")
  if ($r.Ref) { $args += @("--branch", $r.Ref) }
  $args += @($r.Url, $dest)
  & git -c advice.detachedHead=false @args
  Write-Host "cloned $($r.Name) $($r.Ref)"
}
