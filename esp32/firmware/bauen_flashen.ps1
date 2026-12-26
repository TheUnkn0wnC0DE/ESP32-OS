# Baut die Firmware und flasht sie: ohne -Board für das Waveshare
# ESP32-P4-WIFI6-Touch-LCD-5, mit -Board guition für das Guition JC4880P443C_I_W.
#
# Drei Programme (eigene App-Partitionen, siehe partitions.csv, seit B0):
# „esp32os“ (ESP32-OS mit Konsole, Pudding-Panik, Würfelwelt; OTA-Platz
# esp32os_a, Updates gehen nach esp32os_b), „doomapp“ und „quakeapp“.
# Standard: alle drei bauen und aufspielen. „factory“ gilt weiter als
# anderer Name für „esp32os“.
#
# Verweigert Windows das Skript: powershell -ExecutionPolicy Bypass -File …
#
#   powershell -File esp32\firmware\bauen_flashen.ps1                 # alle Programme, Anschluss COM3
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Port COM5      # anderer Anschluss
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Board guition  # Guition
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Board waveshare-lcd-x -Nur esp32os # 10.1 Zoll, experimentell
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Nur esp32os    # nur eines (esp32os/doomapp/quakeapp)
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Bin hwtest     # Hardware-Test
#   powershell -File esp32\firmware\bauen_flashen.ps1 -NurBauen       # nichts aufspielen
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Monitor 60     # 60 s Log mitschreiben
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Anhalten       # danach nicht starten
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Daten abbild.bin # FAT-Abbild „daten“ aufspielen
#     (Abbild aus werkzeuge\daten_abbild.py; enthält u. a. DOOM1.WAD). Das
#     ersetzt alles im internen Speicher, auch Notizen und Spielstände. Die
#     Quake-PAK liegt auf der SD-Karte unter ESP32-OS\quake\pak0.pak.
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Wlan           # mit Testnetz (W0)
#     Liest SSID=… und PASSWORT=… aus wlan.local im Repo-Wurzelordner (in
#     .gitignore). Die Werte gehen nur als Build-Variablen in die Firmware,
#     dieses Skript gibt sie nie aus.
#   powershell -File esp32\firmware\bauen_flashen.ps1 -ChipRevision rev3_x
#     ESP32-P4 mit Chip-Revision v3.x (nur die beiden Waveshare-Boards). Die
#     Revision zeigt `espflash board-info`; Standard ist rev1_3 für v1.x.
#   powershell -File esp32\firmware\bauen_flashen.ps1 -Release -NurBauen  # Release-Firmware (O8)
#     Release-Firmware darf NIE WLAN-Zugangsdaten enthalten. -Release prüft das
#     dreifach und bricht sonst ab:
#     1. -Release zusammen mit -Wlan wird abgelehnt.
#     2. Ist vor dem Start irgendeine Umgebungsvariable ESP32OS_WLAN_* gesetzt
#        (Sitzung, Benutzer oder System), bricht das Skript ab, statt sie still
#        zu entfernen – die Firmware liest SSID/PASSWORT per option_env! beim
#        Übersetzen, ESP32OS_WLAN_VERGESSEN gehört auch nicht in ein Release.
#     3. Nach dem Bau wird jedes erzeugte Abbild (.elf und .bin) Byte für Byte
#        nach SSID und Passwort aus wlan.local durchsucht (falls die Datei
#        existiert); ein Treffer löscht die Abbilder und bricht ab. Ausgegeben
#        werden nie die Werte, nur das Ergebnis.
#     Cargo baut neu, wenn sich eine per option_env! gelesene Variable ändert;
#     Punkt 3 fängt trotzdem jeden Rest aus einem früheren -Wlan-Bau ab.
#
# Windows-Besonderheiten (alle hier erledigt):
# * esp-idf-sys verlangt kurze Pfade (Ausgabeordner ≤ 88 Zeichen) → Build-Ordner C:\eo.
# * Liegt der Build-Ordner ausserhalb des Projekts, findet esp-idf-sys die
#   Einstellungen in Cargo.toml nur über CARGO_WORKSPACE_DIR.
# * Ein "%" im Projektpfad bricht Batchdateien von ESP-IDF → das Projekt
#   wird über ein virtuelles Laufwerk (subst O:) angesprochen.
# * Komponenten aus der Registry (esp_hosted) haben sehr lange Pfade →
#   Zwischenspeicher C:\ec (IDF_COMPONENT_CACHE_PATH), esp_hosted selbst als
#   gekürzte Kopie unter C:\ec (werkzeuge\komponenten_holen.py).
# * bindgen braucht libclang (winget install LLVM.LLVM).
# Werkzeuge: rustup (Toolchain aus rust-toolchain.toml), cargo install ldproxy
# espflash --locked, LLVM, Python 3 mit Pillow und Git für Windows (sein Perl
# brauchen die Quellen des Browsers). Einzeln steht es in der README im
# Abschnitt „Building“.
param(
    [ValidateSet('pudding-p4', 'hwtest', 'panelmess')][string]$Bin = 'pudding-p4',
    # Board (PR #3): waveshare (ESP32-P4-WIFI6-Touch-LCD-5, 32 MB) oder
    # guition (JC4880P443C_I_W, 16 MB, USB-Serial/JTAG) oder
    # waveshare-lcd-x (10.1 Zoll, experimentell, 32 MB)
    [ValidateSet('waveshare', 'guition', 'waveshare-lcd-x')][string]$Board = 'waveshare',
    [string]$Port = 'COM3',
    [ValidateSet('alle', 'esp32os', 'factory', 'doomapp', 'quakeapp')][string]$Nur = 'alle',
    [switch]$NurBauen,
    [string]$Daten = '',
    [switch]$Wlan,
    # Nur Entwickler-Build: OTA und andere Entwicklerwerkzeuge.
    [switch]$Developer,
    # Release-Firmware: ohne WLAN-Zugangsdaten, mit Prüfung (siehe Kopf)
    [switch]$Release,
    # Board nach dem Aufspielen nicht starten (erster Start erst beim
    # Mitschnitt, z. B. bildschirmfoto.py --reset)
    [switch]$Anhalten,
    [int]$Monitor = 0,
    # Chip-Revision des ESP32-P4: v1.x oder v3.x (sdkconfig.defaults.rev…)
    [ValidateSet('rev1_3', 'rev3_x')][string]$ChipRevision = 'rev1_3'
)
$danach = @()
if ($Anhalten) { $danach = @('--after', 'no-reset') }
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if ($ChipRevision -eq 'rev3_x' -and $Board -eq 'guition') { throw 'ChipRevision rev3_x gibt es nur für waveshare und waveshare-lcd-x' }

# Release (O8): nie mit WLAN-Zugangsdaten (Prüfungen 1 und 2, siehe Kopf)
if ($Release) {
    if ($Developer) { throw 'Release: -Developer ist verboten (Release-Firmware ohne Entwicklerfunktionen)' }
    if ($Wlan) { throw 'Release: -Wlan ist verboten (Release-Firmware ohne WLAN-Zugangsdaten)' }
    $gesetzt = @()
    foreach ($ziel in 'Process', 'User', 'Machine') {
        $alle = [Environment]::GetEnvironmentVariables($ziel)
        foreach ($k in $alle.Keys) {
            # WLAN-Zugangsdaten und alle Entwicklungs-Schalter (Autopilot,
            # Testordner, Spiel-Tippen, Selbsttests, Fotos …) – sie wirken
            # zur Übersetzungszeit und gehören nie in ein Release
            if ($k -like 'ESP32OS_*' -or $k -like 'KERN_*TEST' -or $k -like 'DOOM_*' -or $k -in 'KONSOLE_AUTOPILOT', 'KONSOLE_BILDER', 'KONSOLE_RUNDGANG', 'KONSOLE_START', 'KONSOLE_WEICH') { $gesetzt += "$k ($ziel)" }
        }
    }
    if ($gesetzt.Count -gt 0) {
        throw ('Release: WLAN- bzw. Entwicklungs-Variablen gesetzt, bitte entfernen: ' + ($gesetzt -join ', '))
    }
}
# Prüfung 3: Abbild enthält weder SSID noch Passwort aus wlan.local. Gibt nur
# das Ergebnis aus, nie die Werte.
function Test-ReleaseAbbild([string]$pfad) {
    # Spieldaten (DOOM1.WAD, pak0.pak) nie im Release (S5, Auftrag 12.8)
    python -I (Join-Path $repo 'esp32\werkzeuge\spieldaten_pruefen.py') $pfad
    if ($LASTEXITCODE -ne 0) { throw "Release: Spieldaten im Abbild $(Split-Path -Leaf $pfad) - Abbild verworfen" }
    $datei = Join-Path $repo 'wlan.local'
    if (-not (Test-Path $datei)) {
        Write-Host "Release-Pruefung $(Split-Path -Leaf $pfad): keine wlan.local, Byte-Suche entfaellt"
        return
    }
    $latin1 = [Text.Encoding]::GetEncoding(28591)
    $inhalt = $latin1.GetString([IO.File]::ReadAllBytes($pfad))
    foreach ($z in Get-Content -Encoding UTF8 $datei) {
        if ($z -match '^\s*(SSID|PASSWORT)\s*=\s*(.+?)\s*$') {
            $art = $Matches[1]
            $wert = $latin1.GetString([Text.Encoding]::UTF8.GetBytes($Matches[2]))
            $Matches = $null
            if ($inhalt.IndexOf($wert, [StringComparison]::Ordinal) -ge 0) {
                $wert = $null
                throw "Release: $art aus wlan.local steht im Abbild $(Split-Path -Leaf $pfad) - Abbild verworfen"
            }
            $wert = $null
        }
    }
    Write-Host "Release-Pruefung $(Split-Path -Leaf $pfad): keine WLAN-Zugangsdaten"
}
# Veröffentlichte Abbilder (.bin) ohne lokale Pfade: weder das Benutzerverzeichnis
# noch der Benutzername dürfen darin stehen (Rust-Panikmeldungen, C-Asserts).
function Test-ReleasePfade([string]$pfad) {
    $latin1 = [Text.Encoding]::GetEncoding(28591)
    $inhalt = $latin1.GetString([IO.File]::ReadAllBytes($pfad))
    $heim = $env:USERPROFILE
    # Pfade ohne Rücksicht auf Gross/klein; der Name allein genau (klein
    # geschrieben steckt er leicht in gewöhnlichen Wörtern, z. B. „framerate“)
    $pruefen = @(
        @($heim, [StringComparison]::OrdinalIgnoreCase),
        @($heim.Replace('\', '/'), [StringComparison]::OrdinalIgnoreCase),
        @((Split-Path -Leaf $heim), [StringComparison]::Ordinal)
    )
    foreach ($p in $pruefen) {
        if ($p[0] -and $inhalt.IndexOf($p[0], $p[1]) -ge 0) {
            throw "Release: lokaler Pfad/Benutzername im Abbild $(Split-Path -Leaf $pfad) - Abbild verworfen"
        }
    }
    Write-Host "Release-Pruefung $(Split-Path -Leaf $pfad): keine lokalen Pfade"
}
# O: muss auf DIESEN Checkout zeigen – sonst baute das Skript den Code eines
# anderen Ordners (z. B. eines Worktrees), auch bei -Release.
$o_ziel = (subst | Where-Object { $_ -like 'O:\: => *' } | Select-Object -First 1)
if ($o_ziel) {
    $o_pfad = ($o_ziel -replace '^O:\\: => ', '').TrimEnd('\')
    if ((Resolve-Path $o_pfad).Path -ne (Resolve-Path $repo).Path) {
        throw "Laufwerk O: zeigt auf '$o_pfad', nicht auf diesen Checkout '$repo' - zuerst 'subst O: /D'"
    }
} elseif (Test-Path 'O:\') {
    throw "Laufwerk O: ist belegt (kein subst) - für den Bau wird O: als subst auf '$repo' gebraucht"
} else {
    subst O: $repo
}

$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' +
    [Environment]::GetEnvironmentVariable('Path', 'User') + ';C:\Program Files\LLVM\bin'
$env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin'
# Bauprofil nur aus Cargo.toml: Stehen in der Umgebung noch die Werte für
# schnelle Zwischenbauten der Tests (opt-level 1), entstünde still eine
# Firmware, deren Bildausgabe 2,5-mal so lange braucht (22.12.).
Get-ChildItem Env: | Where-Object { $_.Name -like 'CARGO_PROFILE_*' -or $_.Name -eq 'RUSTFLAGS' } | ForEach-Object {
    Write-Warning "$($_.Name)=$($_.Value) gilt für die Firmware nicht"
    Remove-Item "Env:$($_.Name)"
}
# Jedes Board baut in einen eigenen Ordner (nie das Abbild des anderen)
$eo = if ($Board -eq 'guition') { 'C:\eo_guition' } elseif ($Board -eq 'waveshare-lcd-x') { 'C:\eo_lcd_x' } else { 'C:\eo' }
# … und jede Chip-Revision: Ein Bau für v3.x mischt sich nie mit einem für v1.x
if ($ChipRevision -eq 'rev3_x') { $eo += '3' }
$groesse = if ($Board -eq 'guition') { '16mb' } else { '32mb' }
$tabelle = if ($Board -eq 'guition') { 'partitions_guition.csv' } else { 'partitions.csv' }
# Steht im Kopf jedes Abbilds. Ohne die Angabe trägt espflash v0.0 bis v1.99
# ein, und ein Chip v3.x startet das Programm nicht.
$revision = @()
if ($ChipRevision -eq 'rev3_x') { $revision = @('--min-chip-rev', '3.0') }
if ($Board -eq 'guition') {
    $env:ESP_IDF_SDKCONFIG_DEFAULTS = 'sdkconfig.defaults;sdkconfig.defaults.rev1_3;sdkconfig.defaults.guition'
} elseif ($Board -eq 'waveshare-lcd-x') {
    $env:ESP_IDF_SDKCONFIG_DEFAULTS = "O:\esp32\firmware\sdkconfig.defaults;O:\esp32\firmware\sdkconfig.defaults.$ChipRevision;O:\esp32\firmware\sdkconfig.defaults.lcd-x"
} elseif ($ChipRevision -eq 'rev3_x') {
    $env:ESP_IDF_SDKCONFIG_DEFAULTS = 'sdkconfig.defaults;sdkconfig.defaults.rev3_x'
} else {
    Remove-Item Env:ESP_IDF_SDKCONFIG_DEFAULTS -ErrorAction SilentlyContinue
}
if ($Board -eq 'waveshare-lcd-x') {
    $env:ESP_IDF_SYS_EXTRA_COMPONENTS_FILE = 'O:\esp32\firmware\extra_components_lcd_x.toml'
} else {
    Remove-Item Env:ESP_IDF_SYS_EXTRA_COMPONENTS_FILE -ErrorAction SilentlyContinue
}
$env:CARGO_TARGET_DIR = $eo
if ($Board -eq 'waveshare-lcd-x') {
    # esp-idf-sys writes its dependency lock in PROJECT_DIR (= workspace).
    # Keep the LCD-X lock separate from the existing boards' lock, one per revision.
    $env:CARGO_WORKSPACE_DIR = if ($ChipRevision -eq 'rev3_x') { 'O:\esp32\firmware\target\lcd-x-v3-project' } else { 'O:\esp32\firmware\target\lcd-x-project' }
    New-Item -ItemType Directory -Force $env:CARGO_WORKSPACE_DIR | Out-Null
    # immer dieselben Fassungen der Komponenten
    $sperre = "$env:CARGO_WORKSPACE_DIR\components_esp32p4.lock"
    $soll = 'O:\esp32\firmware\components_lcd_x.lock'
    # (nur bei anderem Inhalt: eine neue Datei liesse ESP-IDF ganz neu bauen)
    $inhalt = { param($p) if (Test-Path $p) { (Get-Content -Raw $p) -replace "`r", '' } }
    if ((& $inhalt $sperre) -ne (& $inhalt $soll)) { Copy-Item $soll $sperre -Force }
} else {
    $env:CARGO_WORKSPACE_DIR = 'O:\esp32\firmware'
}
# Zwischenspeicher des Komponenten-Managers mit kurzem Pfad: esp_hosted
# enthält Beispiele mit sehr tiefen Ordnern (Windows-Grenze 260 Zeichen).
$env:IDF_COMPONENT_CACHE_PATH = 'C:\ec'
# Testnetz (W0): nur aus der lokalen Datei wlan.local, nie ausgeben
Remove-Item Env:ESP32OS_WLAN_SSID, Env:ESP32OS_WLAN_PASSWORT -ErrorAction SilentlyContinue
if ($Wlan) {
    $datei = Join-Path $repo 'wlan.local'
    if (-not (Test-Path $datei)) { throw 'wlan.local fehlt (Repo-Wurzel, Zeilen SSID=... und PASSWORT=...)' }
    foreach ($z in Get-Content -Encoding UTF8 $datei) {
        if ($z -match '^\s*SSID\s*=\s*(.+?)\s*$') { $env:ESP32OS_WLAN_SSID = $Matches[1] }
        if ($z -match '^\s*PASSWORT\s*=\s*(.+?)\s*$') { $env:ESP32OS_WLAN_PASSWORT = $Matches[1] }
    }
    $Matches = $null
    if (-not $env:ESP32OS_WLAN_SSID -or -not $env:ESP32OS_WLAN_PASSWORT) { throw 'wlan.local: SSID oder PASSWORT fehlt' }
}

# H4: Gerätepunkte je logischem Punkt, in Vierteln (kern::mass). Nur diese
# Fassung der Symbole kommt ins Abbild.
$env:ESP32OS_MASS = if ($Board -eq 'guition') { '5' } else { '8' }

# Programm → Cargo-Merkmal, Adresse und Name der App-Partition.
$programme = @(
    @{ Name = 'esp32os';  Merkmal = '';      Platz = 'esp32os_a'; Adresse = '0x20000' },
    @{ Name = 'doomapp';  Merkmal = 'doom';  Platz = 'doomapp';   Adresse = $(if ($Board -eq 'guition') { '0xBC0000' } else { '0xC00000' }) },
    @{ Name = 'quakeapp'; Merkmal = 'quake'; Platz = 'quakeapp';  Adresse = $(if ($Board -eq 'guition') { '0xD80000' } else { '0xE00000' }) }
)
if ($Board -eq 'guition') {
    foreach ($p in $programme) { $p.Merkmal = (@('guition') + @($p.Merkmal | Where-Object { $_ })) -join ',' }
} elseif ($Board -eq 'waveshare-lcd-x') {
    foreach ($p in $programme) { $p.Merkmal = (@('waveshare-lcd-x') + @($p.Merkmal | Where-Object { $_ })) -join ',' }
}
if ($Developer) {
    foreach ($p in $programme) { $p.Merkmal = (@($p.Merkmal, 'developer') | Where-Object { $_ }) -join ',' }
}
if ($Nur -eq 'factory') { $Nur = 'esp32os' }
if ($Bin -ne 'pudding-p4') { $programme = @($programme[0]) }
elseif ($Nur -ne 'alle') { $programme = @($programme | Where-Object { $_.Name -eq $Nur }) }

Push-Location O:\esp32\firmware
try {
    # Gekürzte lokale Kopien von Registry-Komponenten (esp_hosted, siehe
    # komponenten\esp32os\idf_component.yml): feste Version, SHA-256 geprüft.
    python werkzeuge\komponenten_holen.py
    if ($LASTEXITCODE -ne 0) { throw 'Komponenten holen fehlgeschlagen' }
    # Quellen des Browsers (SHA-256 geprüft; beim zweiten Mal nichts zu tun).
    # ESP-IDF übersetzt ihn nach einer Liste, die die Kiste netsurf schreibt:
    # neu, wenn sie fehlt oder sich an der Kiste etwas geändert hat.
    if (-not $env:NETSURF_QUELLEN) {
        python ..\netsurf\werkzeuge\quellen_holen.py
        if ($LASTEXITCODE -ne 0) { throw 'Quellen des Browsers holen fehlgeschlagen' }
    }
    $ns = if ($env:NETSURF_QUELLEN) { $env:NETSURF_QUELLEN } else { 'C:\ns\3.11' }
    $liste = "$ns\erzeugt\netsurf_quellen.cmake"
    $kiste = Get-ChildItem O:\esp32\netsurf\build.rs, O:\esp32\netsurf\c, O:\esp32\netsurf\compat, O:\esp32\netsurf\js -File -Recurse | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not (Test-Path $liste) -or $kiste.LastWriteTime -gt (Get-Item $liste).LastWriteTime) {
        Remove-Item $liste -ErrorAction SilentlyContinue
        $env:NETSURF_LIST_ONLY = '1'
        Push-Location O:\esp32\netsurf
        cargo check --release --target-dir "$eo\liste"
        $r = $LASTEXITCODE
        Pop-Location
        Remove-Item Env:NETSURF_LIST_ONLY
        if ($r -ne 0) { throw 'Liste der Browser-Quellen fehlgeschlagen' }
        # (Cargo schreibt sie nicht noch einmal, wenn sich nichts geändert hat)
        if (-not (Test-Path $liste)) { throw "Liste der Browser-Quellen fehlt: $eo\liste loeschen und neu bauen" }
    }
    # esp-idf-sys bemerkt Änderungen am C-Code der Komponenten (Doom, Quake)
    # nicht: dann sdkconfig.defaults anfassen – ESP-IDF baut neu (nur Geändertes).
    $stempel = "$eo\doom_c.stamp"
    New-Item -ItemType Directory -Force $eo | Out-Null
    # (auch die angepasste esp_hosted-Kopie unter C:\ec, siehe komponenten_holen.py)
    $neuste = Get-ChildItem O:\esp32\doom\doomgeneric, O:\esp32\quake\quakegeneric, O:\esp32\firmware\komponenten, O:\esp32\kolibri\kolibri_c, O:\esp32\kolibri\c, O:\esp32\kolibri\include, O:\esp32\netsurf\c, C:\ec\v3.1.0 -File -Recurse | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not (Test-Path $stempel) -or $neuste.LastWriteTime -gt (Get-Item $stempel).LastWriteTime) {
        (Get-Item O:\esp32\firmware\sdkconfig.defaults).LastWriteTime = Get-Date
        New-Item -ItemType File -Force $stempel | Out-Null
    }
    $elf = "$eo\riscv32imafc-esp-espidf\release\$Bin"
    # Pfade im Benutzerverzeichnis (.rustup, .cargo, Repo) in Panikmeldungen
    # und Debug-Infos als ~ (C-Code: -ffile-prefix-map in den Komponenten)
    $pfadschutz = "target.riscv32imafc-esp-espidf.rustflags=['--remap-path-prefix=$($env:USERPROFILE)=~']"
    foreach ($p in $programme) {
        if ($p.Merkmal) {
            cargo build --release --bin $Bin --config $pfadschutz --features $p.Merkmal
        } else {
            cargo build --release --bin $Bin --config $pfadschutz
        }
        if ($LASTEXITCODE -ne 0) { throw "Build $($p.Name) fehlgeschlagen" }
        Copy-Item $elf "$eo\$($p.Name).elf" -Force
        # espflash trägt sonst 40 MHz in den Kopf ein; der Bootloader stellt den
        # Flash danach ein. 80 MHz ist die Vorgabe von ESP-IDF für diesen Chip
        # (ab Revision 1) und halbiert das Laden des Abbilds beim Start.
        # Mit der Partitionstabelle bricht espflash ab, wenn das Abbild nicht in
        # seinen Platz passt (sonst schriebe das Release über Platz B)
        espflash save-image --chip esp32p4 --flash-freq 80mhz --flash-size $groesse @revision --partition-table $tabelle --target-app-partition $p.Platz "$eo\$($p.Name).elf" "$eo\$($p.Name).bin"
        if ($LASTEXITCODE -ne 0) { throw "Abbild $($p.Name) fehlgeschlagen (zu gross für $($p.Platz) in ${tabelle}? Meldung von espflash oben)" }
        if ($Release) {
            try {
                Test-ReleaseAbbild "$eo\$($p.Name).elf"
                Test-ReleaseAbbild "$eo\$($p.Name).bin"
                Test-ReleasePfade "$eo\$($p.Name).bin"
            } catch {
                Remove-Item "$eo\$($p.Name).elf", "$eo\$($p.Name).bin" -Force -ErrorAction SilentlyContinue
                throw
            }
        }
    }
    if ($NurBauen) { return }
    # Bootloader von ESP-IDF (mit Rollback, CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE)
    $boot = Get-ChildItem "$eo\riscv32imafc-esp-espidf\release\build\esp-idf-sys" -Filter bootloader.bin -Recurse | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    foreach ($p in $programme) {
        if ($p.Name -eq 'esp32os') {
            # Mit Bootloader und Partitionstabelle; otadata löschen → Start in esp32os_a.
            espflash flash --port $Port --baud 921600 --flash-freq 80mhz --flash-size $groesse @revision --bootloader $boot.FullName --partition-table $tabelle --target-app-partition esp32os_a --erase-parts otadata --non-interactive @danach "$eo\esp32os.elf"
        } else {
            espflash write-bin --port $Port --baud 921600 --non-interactive @danach $p.Adresse "$eo\$($p.Name).bin"
        }
        if ($LASTEXITCODE -ne 0) { throw "Aufspielen $($p.Name) fehlgeschlagen (Board an `"USB TO UART`"? Sonst BOOT halten + RESET)" }
    }
    if ($Daten) {
        # Partition „daten“ (FAT mit Verschleissausgleich, siehe partitions.csv).
        # Das Journal davor löschen: es gehört zum alten Inhalt (Z77)
        espflash erase-region --port $Port --baud 921600 --non-interactive --after no-reset 0x12000 0xE000
        if ($LASTEXITCODE -ne 0) { throw 'Journal löschen fehlgeschlagen' }
        espflash write-bin --port $Port --baud 921600 --non-interactive $(if ($Board -eq 'guition') { '0xF40000' } else { '0x1000000' }) $Daten
        if ($LASTEXITCODE -ne 0) { throw 'Daten-Abbild aufspielen fehlgeschlagen' }
    }
    if ($Monitor -gt 0) {
        $log = Join-Path $env:TEMP "esp32_$Bin.log"
        $p = Start-Process espflash -ArgumentList @('monitor', '--port', $Port, '--non-interactive') `
            -RedirectStandardOutput $log -PassThru -NoNewWindow
        if (-not $p.WaitForExit($Monitor * 1000)) { Stop-Process $p -Force }
        Get-Content $log
    }
} finally {
    Pop-Location
}
