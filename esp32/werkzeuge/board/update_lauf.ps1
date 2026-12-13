# Update über WLAN am Board mit lokaler Testquelle (Auftrag 6.12., Teil 2)
#
# Nie über ein öffentliches Release: update_testquelle.py auf diesem PC
# antwortet wie die GitHub-API, die Firmware ist mit
# ESP32OS_UPDATE_QUELLE=http://<PC>:<Port> gebaut (nur dann nimmt sie HTTP).
#
# Ablauf je Fall:
# 1. Abbild „neu“ bauen (ohne Autopilot) und in die Testquelle legen –
#    unter dem Namen, den der Updater dieses Boards lädt
#    (guition-esp32os.bin bzw. esp32os.bin).
# 2. Abbild „alt“ mit Autopilot bauen und aufspielen (Start in Platz A):
#    Einstellungen öffnen, System, „Nach Updates suchen“, „Installieren“ –
#    getippt wie ein Finger (!knopf: Knopf an seiner echten Stelle).
# 3. Log mitschneiden (Neustarts: Wiederverbinden), danach das Board noch
#    einmal neu starten und den Startplatz zeigen.
#
# Fälle:
#   erfolg  – richtiges Abbild: Neustart in Platz B, dort gültig markiert
#   sha     – Prüfsumme falsch: nicht installiert, bleibt in Platz A
#   abbruch – Verbindung bricht nach 2 MB ab: nicht installiert, Platz A
#   defekt  – Abbild startet nicht (ESP32OS_DEFEKT): Bootloader-Rollback auf A
#   fremd   – Abbild des anderen Boards unter dem eigenen Namen: abgelehnt
#
#   powershell -ExecutionPolicy Bypass -File esp32\werkzeuge\board\update_lauf.ps1 -Ziel C:\pfad\u1 -Fall erfolg
param(
    [Parameter(Mandatory)][string]$Ziel,
    [Parameter(Mandatory)][ValidateSet('erfolg', 'sha', 'abbruch', 'defekt', 'fremd')][string]$Fall,
    [ValidateSet('waveshare', 'guition')][string]$Board = 'guition',
    [string]$Port = 'COM6',
    [int]$Sekunden = 300,
    [int]$QuellPort = 8765,
    # „neu“ schon in der Testquelle (nur „alt“ bauen)
    [switch]$NeuVorhanden
)
$env:PYTHONIOENCODING = 'utf-8'
$esp32 = Resolve-Path "$PSScriptRoot\..\.."
New-Item -ItemType Directory -Force $Ziel | Out-Null
$eo = if ($Board -eq 'guition') { 'C:\eo_guition' } else { 'C:\eo' }
$anderes = if ($Board -eq 'guition') { 'C:\eo' } else { 'C:\eo_guition' }
$praefix = if ($Board -eq 'guition') { 'guition-' } else { '' }
$ip = python -c "import socket;s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.connect(('10.255.255.255',1));print(s.getsockname()[0])"
$quelle = "http://${ip}:$QuellPort"
$q = "$Ziel\quelle"

function Umgebung-Leeren {
    Get-ChildItem Env: | Where-Object { $_.Name -like 'ESP32OS_*' -or $_.Name -like 'KONSOLE_*' } |
        ForEach-Object { Remove-Item "Env:$($_.Name)" }
}
function Bauen([string]$name, [string[]]$zusatz) {
    & powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Board $Board -Port $Port -Nur esp32os -Wlan @zusatz *> "$Ziel\bau_$name.log"
    $rc = $LASTEXITCODE
    Umgebung-Leeren
    if ($rc -ne 0) { "BAU $name FEHLER $rc (siehe $Ziel\bau_$name.log)"; exit 1 }
}

# 1) „neu“
if (-not $NeuVorhanden) {
    Remove-Item -Recurse -Force $q -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $q | Out-Null
    if ($Fall -eq 'fremd') {
        # Abbild des anderen Boards (aktueller Bau dort) unter dem eigenen Namen
        if (-not (Test-Path "$anderes\esp32os.bin")) { "Abbild des anderen Boards fehlt: $anderes\esp32os.bin"; exit 1 }
        Copy-Item "$anderes\esp32os.bin" "$q\${praefix}esp32os.bin"
    } else {
        Umgebung-Leeren
        $env:ESP32OS_UPDATE_QUELLE = $quelle
        $env:ESP32OS_SETUP_ERLEDIGT = '1'
        if ($Fall -eq 'defekt') { $env:ESP32OS_DEFEKT = '1' }
        Bauen 'neu' @('-NurBauen')
        Copy-Item "$eo\esp32os.bin" "$q\${praefix}esp32os.bin"
    }
}

# 2) „alt“ mit Autopilot: WLAN abwarten, Einstellungen → System (Kachel 210)
#    → Suchen (160) → Installieren (161)
Umgebung-Leeren
$env:ESP32OS_UPDATE_QUELLE = $quelle
$env:ESP32OS_SETUP_ERLEDIGT = '1'
$env:ESP32OS_AUTOPILOT = '25000:0:0:9,40000:!start einstellungen,44000:!knopf einstellungen 210,48000:!knopf einstellungen 160,60000:!foto 1,62000:!knopf einstellungen 161,64000:!log update angetippt'
Bauen 'alt' @('-Anhalten')

# 3) Testquelle starten, mitschneiden
$opt = @()
if ($Fall -eq 'sha') { $opt = @('--sha-falsch') }
if ($Fall -eq 'abbruch') { $opt = @('--abbruch-nach', '2000000') }
$server = Start-Process python -ArgumentList (@('-u', "`"$PSScriptRoot\update_testquelle.py`"", "`"$q`"", '--port', $QuellPort, '--tag', 'v9.9.9') + $opt) `
    -RedirectStandardOutput "$Ziel\quelle_log.txt" -RedirectStandardError "$Ziel\quelle_fehler.txt" -PassThru -NoNewWindow
try {
    cmd /c "python -u `"$esp32\firmware\bildschirmfoto.py`" $Sekunden `"$Ziel\fotos`" $Port --reset --name update > `"$Ziel\board_log.txt`" 2>&1"
    # noch einmal neu starten: von welchem Platz startet das Board jetzt?
    cmd /c "python -u `"$esp32\firmware\bildschirmfoto.py`" 25 `"$Ziel\fotos`" $Port --reset --name danach > `"$Ziel\board_log_danach.txt`" 2>&1"
} finally {
    Stop-Process $server -Force -ErrorAction SilentlyContinue
}
& python "$esp32\firmware\werkzeuge\log_schwaerzen.py" "$Ziel\board_log.txt"
& python "$esp32\firmware\werkzeuge\log_schwaerzen.py" "$Ziel\board_log_danach.txt"

$muster = 'Update:|als g.{1,2}ltig markiert|Rollback|ESP32OS_DEFEKT|OTA|Abbild|Pr.{1,2}fsumme|Autopilot: Knopf|PANIK|Guru|rst:0x|SERIELL'
"=== ${Fall}: Board-Log ==="
Select-String -Path "$Ziel\board_log.txt" -Pattern $muster -Encoding UTF8 | ForEach-Object { $_.Line }
"=== ${Fall}: nach erneutem Start ==="
Select-String -Path "$Ziel\board_log_danach.txt" -Pattern 'als g.{1,2}ltig markiert|Rollback' -Encoding UTF8 | ForEach-Object { $_.Line }
"=== ${Fall}: Testquelle ==="
Get-Content "$Ziel\quelle_log.txt"
