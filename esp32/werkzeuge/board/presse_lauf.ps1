# Pressefotos am Board: je Szene ein Entwicklungs-Build, der das Programm
# beim Start (bzw. nach dem WLAN-Verbinden) öffnet, Fotos aus dem
# Framebuffer (bildschirmfoto.py) nach <Ziel>\<szene>\. Auswahl und Prüfung
# auf private Daten (WLAN-Name, IP, Namen) danach von Hand, die gewählten
# Bilder kommen nach docs/press/. Nur eigene Testdateien (Musik_Test,
# PDF_Test); das Wetter zeigt einen festen Ort, ohne ihn zu speichern.
# Oberfläche englisch (ESP32OS_SPRACHE, nur im Build). Am Ende normale
# Firmware (esp32os, bei Spielen auch doomapp/quakeapp).
#
#   powershell -File esp32\werkzeuge\board\presse_lauf.ps1 -Ziel C:\pfad\presse [-Szenen startmenue,browser]
param(
    [Parameter(Mandatory)][string]$Ziel,
    [string[]]$Szenen = @('startmenue', 'browser', 'dateimanager', 'pdf', 'wetter', 'taskmanager', 'musik', 'doom', 'quake'),
    [string]$Port = 'COM3',
    # Board am Port (Z45: ohne diese Angabe baute das Skript immer für das
    # Waveshare – am Guition-Port wäre die falsche Firmware gelandet)
    [ValidateSet('waveshare', 'guition')][string]$Board = 'waveshare'
)
# Logs als UTF-8 (PowerShell 5 schriebe mit *> UTF-16)
$env:PYTHONIOENCODING = 'utf-8'
$esp32 = Resolve-Path "$PSScriptRoot\..\.."
New-Item -ItemType Directory -Force $Ziel | Out-Null

function Umgebung-Leeren {
    Get-ChildItem Env: | Where-Object { $_.Name -like 'ESP32OS_*' -or $_.Name -like 'KONSOLE_*' } |
        ForEach-Object { Remove-Item "Env:$($_.Name)" }
}

function Bauen([string]$Nur, [string]$Log) {
    & powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur $Nur -Board $Board -Port $Port -Anhalten *> $Log
    if ($LASTEXITCODE -ne 0) { Umgebung-Leeren; Write-Host "BAU FEHLER $Nur (siehe $Log)"; exit 1 }
}

# Szene: Umgebung (Name=Wert), Fotozeiten, Laufzeit; Spiel = doomapp/quakeapp
$alle = [ordered]@{
    'desktop'      = @{ Umg = @{}; Bilder = '20'; Sek = 45 }
    # Z53: dunkles Design (nur im Testbuild an, nicht gespeichert)
    'dunkel'       = @{ Umg = @{ ESP32OS_DUNKEL_TEST = '1'; ESP32OS_START = 'einstellungen display' }; Bilder = '20'; Sek = 40 }
    # Z51: Schoner nach 15 s sperrt (Always-on), Tipp weckt, Tipp auf „Entsperren“
    'sperre'       = @{ Umg = @{ ESP32OS_SCHONER_S = '15'; ESP32OS_SPERRE_TEST = '1'; ESP32OS_AUTOPILOT = '32000:320:150:1,32120:320:150:0,38000:320:291:1,38120:320:291:0' }; Bilder = '28,35,44'; Sek = 60 }
    # Z67: Sperre nach 20 s ohne Berührung (Bildschirm bleibt an), Always-on
    # nach 45 s (nur dieser Build, nichts gespeichert)
    # Z79: Bilderrahmen nach 15 s, zwei Bilder im Wechsel (Ordner im internen
    # Speicher als Karte; nur ohne echte SD-Karte), danach aufwecken
    'bilderrahmen' = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_SCHONER_S = '15'; ESP32OS_SPERRE_TEST = 'fotos'; ESP32OS_AUTOPILOT = '100000:320:150:1,100120:320:150:0' }; Bilder = '30,88,105'; Sek = 120 }
    # Z78: sichern, zurückholen (zwei Tipps), Neustart – nur an einem Board
    # mit gesichertem Speicher
    'sicherung'    = @{ Umg = @{ ESP32OS_KARTE_TEST = '1'; ESP32OS_START = 'einstellungen storage'; ESP32OS_AUTOPILOT = '15000:!knopf einstellungen 165,24000:!knopf einstellungen 166,28000:!knopf einstellungen 166' }; Bilder = '12,20,26'; Sek = 50 }
    'sperre_zeit'  = @{ Umg = @{ ESP32OS_SCHONER_S = '45'; ESP32OS_SPERRE_TEST = '1'; ESP32OS_SPERREN_NACH_S = '20' }; Bilder = '15,32,55'; Sek = 65 }
    # Z81: Oberfläche in den drei Stilen (stellt Stil und Design am Board um)
    'oberflaeche'  = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,17000:!start @menu,21000:!ende @menu,21500:!start @schnell,25000:!ende @schnell,25500:!start einstellungen style,30000:!ende einstellungen,30500:!start dateimanager /sys,34500:!ende dateimanager,35000:!start rechner,38500:!ende rechner,39000:!stil 0 1,44000:!start @menu,48000:!ende @menu,48500:!start musik,52000:!ende musik,52500:!stil 2 0,58000:!start @menu,62000:!ende @menu,62500:!start einstellungen,66500:!ende einstellungen,67000:!start browser,76500:!ende browser,79000:!stil 0 0' }; Bilder = '16,20,24,29,33,37,43,47,51,57,61,65,75,84'; Sek = 95 }
    # Z81: Tempo der Oberfläche ohne Fotos dazwischen (Zeilen „Startmenü:“,
    # „Fenster eingeblendet“ im Log)
    'tempo'        = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,18000:!start @menu,21000:!ende @menu,22000:!start @menu,25000:!ende @menu,26000:!start einstellungen style,30000:!ende einstellungen,31000:!start dateimanager /sys,35000:!ende dateimanager,36000:!start rechner,39000:!ende rechner,40000:!start kalender,43000:!ende kalender,44000:!start @menu,47000:!ende @menu,48000:!messen,50000:!messen' }; Bilder = '54'; Sek = 60 }
    # Z81: Übergänge am Gerät (Zeilen „Übergang: N Stufen in M ms“): Seite,
    # Seite, Seite, zu, Monat, zu, dunkel, hell, zu, Startmenü, entsperren
    'bewegung'     = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,18000:!start einstellungen,22000:99:186:1,22080:99:186:0,24000:99:224:1,24080:99:224:0,26000:99:186:1,26080:99:186:0,32000:612:24:1,32080:612:24:0,34000:!start kalender,37000:535:70:1,37080:535:70:0,39000:542:26:1,39080:542:26:0,41000:!start einstellungen style,45000:413:238:1,45080:413:238:0,49000:275:238:1,49080:275:238:0,53000:612:24:1,53080:612:24:0,55000:!start @menu,58000:!ende @menu,60000:!start @sperre,64000:320:287:1,64080:320:287:0' }; Bilder = '68'; Sek = 75 }
    # Z85, Z86, Z88: Pille, Karte, Pause, Übersicht, gewählt, Übersicht, leer,
    # WLAN-Karte (zwei Messungen, danach zurückgenommen)
    'neu'          = @{ Umg = @{ ESP32OS_AUTOPILOT = '12000:!stil 0 0,17000:!start uhr,20000:!knopf uhr 4,21000:!knopf uhr 24,23000:74:336:1,23080:74:336:0,28000:320:336:1,28080:320:336:0,33000:!knopf @inselkarte 101,36000:100:60:1,36080:100:60:0,38000:!start kalender,41000:!start rechner,44000:!start einstellungen,48000:330:346:1,48025:330:333:1,48050:330:320:1,48075:330:307:1,48100:330:294:1,48125:330:281:1,48150:330:268:1,48175:330:255:1,48200:330:242:1,48230:330:242:0,53000:216:190:1,53080:216:190:0,56000:330:346:1,56025:330:333:1,56050:330:320:1,56075:330:307:1,56100:330:294:1,56125:330:281:1,56150:330:268:1,56175:330:255:1,56200:330:242:1,56230:330:242:0,60000:320:287:1,60080:320:287:0,64000:!start wlananalyse,69000:!knopf wlananalyse 13,72000:180:160:1,72080:180:160:0,77000:420:190:1,77080:420:190:0,85000:!knopf wlananalyse 40,87000:!knopf wlananalyse 40,89000:!ende wlananalyse,91000:!pruef 1,92000:!start @notify Probe vom Autopilot,98000:!start @schnell,103000:!ende @schnell' }; Bilder = '26,31,34,51,55,59,63,76,83,94,101'; Sek = 112 }
    'startmenue'   = @{ Umg = @{ ESP32OS_AUTOPILOT = '20000:40:340:1,20120:40:340:0' }; Bilder = '24'; Sek = 50 }
    'browser'      = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://en.wikipedia.org/wiki/ESP32' }; Bilder = '60,80'; Sek = 110 }
    'browser_hn'   = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://news.ycombinator.com/' }; Bilder = '45,70'; Sek = 100 }
    'browser_wiki' = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser https://en.m.wikipedia.org/wiki/ESP32' }; Bilder = '60,90,120'; Sek = 150 }
    # Z74: JavaScript samt Vorspann (js/vorspann.js, komprimiert im Abbild):
    # erwartet „JS/7/14/21/x/1“ (Event und querySelector kommen aus dem
    # Vorspann, normalize() aus den Unicode-Tabellen von QuickJS)
    'browser_js'   = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'browser data:text/html,<h1>fehlt</h1><script>document.querySelector("h1").textContent="JS/"+[1,2,3].map(x=>x*7).join("/")+"/"+new/**/Event("x").type+"/"+"u\u0308".normalize().length</script>' }; Bilder = '35'; Sek = 50 }
    'dateimanager' = @{ Umg = @{ ESP32OS_START = 'dateimanager /sys' }; Bilder = '20'; Sek = 45 }
    'pdf'          = @{ Umg = @{ ESP32OS_PDF_TEST = '1'; ESP32OS_START = 'pdfbetrachter /sd0/1/ESP32-OS/PDF_Test/quickstart.pdf' }; Bilder = '25'; Sek = 50 }
    'wetter'       = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'wetter zeigen:46.948:7.4474:Bern' }; Bilder = '45,60'; Sek = 90 }
    'taskmanager'  = @{ Umg = @{ ESP32OS_START = 'info;matrix;passwordgen;taskmanager' }; Bilder = '25'; Sek = 50 }
    'musik'        = @{ Umg = @{ ESP32OS_MUSIK_TEST = '1'; ESP32OS_START = 'musik /sd0/1/ESP32-OS/Musik_Test/Test tone.mp3' }; Bilder = '5'; Sek = 40 }
    'appstore'     = @{ Umg = @{ ESP32OS_START = 'appstore' }; Bilder = '15'; Sek = 40 }
    # Z45: WLAN-Analyse mit echten Netzen (Fotos zeigen fremde WLAN-Namen:
    # nur lokal ansehen, nicht ins Repo)
    # Z59: Nachrichten mit echten Feeds (Vorgaben); Reiter SRF, heise, dann
    # erste Meldung von heise öffnen – speichert nichts
    'rss'          = @{ Umg = @{ ESP32OS_START_NACH_WLAN = 'rss'; ESP32OS_AUTOPILOT = '55000:!knopf rss 11,80000:!knopf rss 12,100000:!knopf rss 30' }; Bilder = '50,75,95,110'; Sek = 125 }
    # Z61: Dateien über WLAN (fester Schlüssel nur im Testbuild); das Skript
    # werkzeuge/board/dateiserver_pruefen.py liest währenddessen vom PC aus
    # Z72: erster Sender (SRF 3), leise; speichert nichts. Licht aus nach
    # 30 s: Der erste Tipp (52 s) weckt nur, der zweite wählt den Sender; ab
    # etwa 85 s spielt er bei dunklem Bildschirm mit WLAN im Sparbetrieb
    # weiter (Zeilen „Radio: … Vorrat“ im Log)
    'radio'        = @{ Umg = @{ ESP32OS_LAUTSTAERKE = '2'; ESP32OS_SCHONER_S = '30'; ESP32OS_START_NACH_WLAN = 'radio'; ESP32OS_AUTOPILOT = '52000:500:20:1,52120:500:20:0,55000:!knopf radio 100' }; Bilder = '54,75,120'; Sek = 150 }
    # Z87: Radio auf dem Sperrbildschirm: läuft, Pause, weiter, nächster
    # Sender, entsperren (danach die Glas-Insel); leise, speichert nichts
    'sperrradio'   = @{ Umg = @{ ESP32OS_LAUTSTAERKE = '2'; ESP32OS_START_NACH_WLAN = 'radio'; ESP32OS_AUTOPILOT = '12000:!stil 0 0,55000:!knopf radio 100,68000:!start @sperre,78000:427:220:1,78080:427:220:0,88000:427:220:1,88080:427:220:0,100000:473:220:1,100080:473:220:0,114000:320:287:1,114080:320:287:0,118000:!start @menu,121000:!ende @menu,122000:!ende radio' }; Bilder = '62,74,84,96,110,117'; Sek = 130 }
    # Z75: Fernbedienung mit festem Schlüssel; waehrenddessen am PC
    # fern_pruefen.py <IP> <Ordner> (misst Bilder und Reaktionszeit)
    'fern'         = @{ Umg = @{ ESP32OS_DATEISERVER_TEST = '1'; ESP32OS_START_NACH_WLAN = 'fern' }; Bilder = '30,75'; Sek = 90 }
    'dateiserver'  = @{ Umg = @{ ESP32OS_DATEISERVER_TEST = '1'; ESP32OS_START_NACH_WLAN = 'dateiserver' }; Bilder = '40,100'; Sek = 120 }
    # Z47: Meshtastic (Beta) – ohne Modul: Hinweis, Pins wieder frei
    'meshtastic'   = @{ Umg = @{ ESP32OS_START = 'meshtastic' }; Bilder = '25'; Sek = 45 }
    # Z63: Schach – Stufe Schwer, Schwarz spielen (Computer eröffnet),
    # e7-e5 (Computer antwortet); Rechenzeit im Log; speichert nichts
    'schach'       = @{ Umg = @{ ESP32OS_SCHACH_TEST = '1'; ESP32OS_START = 'schach'; ESP32OS_AUTOPILOT = '15000:537:205:1,15120:537:205:0,17000:368:247:1,17120:368:247:0,24000:138:240:1,24120:138:240:0,25500:138:182:1,25620:138:182:0' }; Bilder = '22,32'; Sek = 45 }
    'wlananalyse'  = @{ Umg = @{ ESP32OS_START = 'wlananalyse' }; Bilder = '30,55'; Sek = 70 }
    'ogg'          = @{ Umg = @{ ESP32OS_MUSIK_TEST = '1'; ESP32OS_OGG_TEST = $env:PRESSE_OGG; ESP32OS_START = 'musik /sd0/1/ESP32-OS/Musik_Test/Test.ogg' }; Bilder = '1,2'; Sek = 35 }
    'doom'         = @{ Umg = @{ KONSOLE_START = 'doom' }; Spiel = 'doomapp'; Bilder = '35,50,65'; Sek = 90 }
    'quake'        = @{ Umg = @{ KONSOLE_START = 'quake' }; Spiel = 'quakeapp'; Bilder = '40,60,80'; Sek = 110 }
}

$spiele = @()
# mit -File kommt die Liste als ein Text („a,b,c“)
$Szenen = @($Szenen | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
foreach ($s in $Szenen) {
    $sz = $alle[$s]
    if (-not $sz) { Write-Host "Unbekannte Szene $s"; exit 1 }
    $z = "$Ziel\$s"
    New-Item -ItemType Directory -Force $z | Out-Null
    Umgebung-Leeren
    if ($sz.Spiel) {
        # Spielprogramm mit Fotozeiten, ESP32-OS startet direkt ins Spiel
        $env:KONSOLE_BILDER = $sz.Bilder
        Bauen $sz.Spiel "$z\bau_spiel.log"
        Umgebung-Leeren
        $spiele += $sz.Spiel
    } else {
        $env:KONSOLE_BILDER = $sz.Bilder
    }
    foreach ($k in $sz.Umg.Keys) { Set-Item "Env:$k" $sz.Umg[$k] }
    # Oberfläche englisch (nur in diesem Build, die Einstellung bleibt)
    $env:ESP32OS_SPRACHE = 'en'
    Bauen 'esp32os' "$z\bau.log"
    Umgebung-Leeren
    cmd /c "python `"$esp32\firmware\bildschirmfoto.py`" $($sz.Sek) `"$z`" $Port --reset --name $s > `"$z\board_log.txt`" 2>&1"
    & python "$esp32\firmware\werkzeuge\log_schwaerzen.py" "$z\board_log.txt" | Out-Null
    $log = Get-Content "$z\board_log.txt" -Encoding UTF8
    $abst = @($log | Select-String -Pattern 'Guru Meditation|abort\(\) was called|PANIK:|Speicher voll').Count
    $bilder = @(Get-ChildItem "$z\$s*.png" -ErrorAction SilentlyContinue).Count
    Write-Host "$s - Bilder $bilder, Abstuerze $abst"
}

# normale Firmware zurück
Umgebung-Leeren
foreach ($sp in ($spiele | Select-Object -Unique)) {
    & powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur $sp -Board $Board -Port $Port *> "$Ziel\bau_normal_$sp.log"
    if ($LASTEXITCODE -ne 0) { Write-Host "NORMALES $sp NICHT GESCHRIEBEN (siehe $Ziel\bau_normal_$sp.log)"; exit 1 }
}
& powershell -NoProfile -File "$esp32\firmware\bauen_flashen.ps1" -Nur esp32os -Board $Board -Port $Port *> "$Ziel\bau_normal.log"
if ($LASTEXITCODE -ne 0) { Write-Host "NORMALE FIRMWARE NICHT GESCHRIEBEN (siehe $Ziel\bau_normal.log)"; exit 1 }
Write-Host "FERTIG"
