param([int]$JamesPid,[string]$Case)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms,System.Drawing,UIAutomationClient,UIAutomationTypes
$Shell=New-Object -ComObject WScript.Shell
function Set-JamesFocus {
  if (('TestDocument' -as [type]) -and [TestDocument]::GetForegroundWindow() -eq (Get-Process -Id $JamesPid).MainWindowHandle) { return }
  if (-not $Shell.AppActivate($JamesPid)) {throw 'James nicht im Vordergrund'}
  Start-Sleep -Milliseconds 250
}
function Send-TestKeys([string]$Keys) {
  [System.Windows.Forms.SendKeys]::SendWait($Keys)
  Start-Sleep -Milliseconds 350
}
function Get-JamesRoot {
  $handle=(Get-Process -Id $JamesPid).MainWindowHandle
  return [System.Windows.Automation.AutomationElement]::FromHandle($handle)
}
function Get-JamesTree {
  $els=(Get-JamesRoot).FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
  return $els
}
function Find-JamesElement([string]$Name,[string]$Kind='Button',[int]$Retries=24) {
  for($try=0;$try -lt $Retries;$try++){
    foreach($el in (Get-JamesTree)){
      if ($el.Current.Name -like $Name -and $el.Current.ControlType.ProgrammaticName -eq "ControlType.$Kind" -and $el.Current.IsEnabled){return $el}
    }
    Start-Sleep -Milliseconds 300
  }
  throw "Nicht gefunden: $Name, $Kind"
}
function Invoke-JamesControl([string]$Name) {
  $el = Find-JamesElement $Name
  $pat = $null
  if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pat)) {
    $pat.Invoke()
  } else {
    $el.SetFocus()
    Send-TestKeys ' '
  }
  Start-Sleep -Milliseconds 520
}
function Set-MiniPrompt([string]$Text) {
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Start-Sleep -Milliseconds 250
  $value=$field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
  if($value.Current.Value.Length -gt 0){
    $value.SetValue('')
    Start-Sleep -Milliseconds 250
    if($value.Current.Value.Length -ne 0){throw 'Eingabefeld nicht leer'}
  }
  Send-TestKeys $Text
  if ($value.Current.Value -cne $Text){throw "Eingabe stimmt nicht mit dem Testauftrag überein: $($value.Current.Value)"}
}
function Open-JamesMini([string]$Text) {
  Set-JamesFocus
  Send-TestKeys '^k'
  Send-TestKeys '^a'
  Send-TestKeys ("/mini "+$Text)
  Send-TestKeys '{ENTER}'
  $null=Find-JamesElement 'Was soll ich tun?' 'Edit'
  Start-Sleep -Milliseconds 500
}
function Select-WindowTest {
  $picker=Find-JamesElement 'Fenster auswählen' 'ComboBox'
  $picker.SetFocus()
  Send-TestKeys '{HOME}'
  Send-TestKeys '{DOWN}'
  $null=Find-JamesElement 'Lokales Bild*' 'Image'
  Start-Sleep -Milliseconds 400
}
function Get-EditorText {
  $mainHandle=(Get-Process -Id $editor.Id).MainWindowHandle
  if(-not ('TestDocument' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class TestDocument {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")] static extern IntPtr Selection(IntPtr hwnd, int msg, IntPtr start, IntPtr end);
  [DllImport("user32.dll")] static extern void mouse_event(int flags, int x, int y, int wheel, IntPtr more);
  public static int Caret(IntPtr parent){
    var edit=FindWindowEx(parent,IntPtr.Zero,"Edit",null);
    return edit==IntPtr.Zero?-1:Selection(edit,176,IntPtr.Zero,IntPtr.Zero).ToInt32()&65535;
  }
  public static void ClickPreview(){
    mouse_event(2,0,0,0,IntPtr.Zero);
    mouse_event(4,0,0,0,IntPtr.Zero);
  }
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr hwndParent, IntPtr prev, string className, string title);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr hwnd, int message, int maxLength, StringBuilder contents);
  public static string Text(IntPtr parent) {
    var edit=FindWindowEx(parent,IntPtr.Zero,"Edit",null);
    if(edit==IntPtr.Zero)return null;
    var content=new StringBuilder(300);
    SendMessage(edit,13,300,content);
    return content.ToString();
  }
}
'@
  }
  $classic=[TestDocument]::Text($mainHandle)
  if ($classic){return $classic}
  $win=[System.Windows.Automation.AutomationElement]::FromHandle($mainHandle)
  $elements=$win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
  foreach ($el in $elements) {
    $pattern=$null
    if($el.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern,[ref]$pattern)){return $pattern.DocumentRange.GetText(-1)}
    if($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$pattern) -and $pattern.Current.Value -like "*Hello from a local test fixture*"){return $pattern.Current.Value}
  }
  throw 'Kein Text im Editor gefunden.'
}
function Invoke-ApprovalClick([string]$Label){
  Set-JamesFocus
  $control=Find-JamesElement $Label
  $control.SetFocus()
  Start-Sleep -Milliseconds 220
  $rect=$control.Current.BoundingRectangle
  $x=[int]($rect.Left+$rect.Width*0.5)
  $y=[int]($rect.Top+$rect.Height*0.5)
  if(!([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Contains($x,$y))){throw "Schaltfläche außerhalb des Bildschirms. $rect"}
  [System.Windows.Forms.Cursor]::Position=New-Object System.Drawing.Point($x,$y)
  Start-Sleep -Milliseconds 300
  if([TestDocument]::GetForegroundWindow() -ne (Get-Process -Id $JamesPid).MainWindowHandle){throw 'Kein Hauptfenster'}
  Write-Host 'Mausfreigabe' $Label $x $y
  [TestDocument]::ClickPreview()
  Start-Sleep -Milliseconds 290
}
function Get-RingCount {
  $s=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bitmap=New-Object System.Drawing.Bitmap($s.Width,$s.Height)
  $g=[System.Drawing.Graphics]::FromImage($bitmap)
  $g.CopyFromScreen(0,0,0,0,$s.Size)
  $aqua=0
  for($x=[int]($s.Width/2)-105;$x -lt ($s.Width/2)+105;$x++){
    for($y=[int]($s.Height/2)-110;$y -lt ($s.Height/2)+110;$y++){
      $c=$bitmap.GetPixel($x,$y)
      if($c.G -gt 220 -and $c.R -gt 65 -and $c.R -lt 110 -and $c.B -gt 180){$aqua++}
    }
  }
  $g.Dispose()
  $bitmap.Dispose()
  return $aqua
}
try {
  Set-JamesFocus
  if($Case -ne 'main'){
    if($Case -eq 'download'){
      $dir=Join-Path $env:LOCALAPPDATA 'James\models'
      $weights=Join-Path $dir 'Qwen3.5-2B-Q4_K_M.gguf'
      if(Test-Path $weights){throw 'Kein leerer Modellordner'}
      Invoke-JamesControl 'Qwen 3.5 2B laden*'
      for($wait=0;$wait -lt 610 -and !(Test-Path $weights);$wait++){
        Start-Sleep -Seconds 1
        if($wait -gt 0 -and $wait % 30 -eq 0 -and (Test-Path "$weights.part")){
          $read=(Get-Item "$weights.part").Length
          Write-Host "Download nach $wait Sekunden:" $read "Bytes"
        }
        if($wait -gt 3 -and $wait % 5 -eq 0){
          foreach ($control in (Get-JamesTree)){
            if ($control.Current.Name -like 'Qwen 3.5 2B laden*' -and $control.Current.IsEnabled){throw 'Modell-Download vorzeitig beendet'}
          }
        }
      }
      if(!(Test-Path $weights)){throw 'Zeitlimit für den Modelldownload im Test erreicht.'}
      $sha=[System.Security.Cryptography.SHA256]::Create()
      $stream=[System.IO.File]::OpenRead($weights)
      try {
        $digest=[BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')
      } finally {
        $stream.Dispose()
        $sha.Dispose()
      }
      Write-Host "SHA-256 Modell" $digest
      if($digest -ne 'aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223'){
        throw 'Das Standardmodell hat nicht den erwarteten Hash.'
      }
      $null=Find-JamesElement 'James starten'
      Write-Host 'Standardmodell direkt über die installierte App erfolgreich geladen und geprüft.'
      $Case='gguf'
    }
    Invoke-JamesControl 'Mini offline öffnen'
    $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
    if($Case -eq 'gguf'){
      $null=Find-JamesElement 'Lokale KI für freie Fragen' 'CheckBox'
    } else {
      Write-Host 'Erststart offline ohne Konto erfolgreich.'
      $null=Find-JamesElement 'Diktieren*'
    }
    foreach($q in @('Beispiel','Wie heisst die Schaltflaeche, mit der ich den Bergsee als Favoriten speichern kann?','Which button saves this place to favorites?', 'Wie heisst die Schaltflaeche, mit der ich den Bergsee als Favoriten speichern kann?')) {
      if($q -eq 'Beispiel'){
        Invoke-JamesControl 'Favoriten'
      } else {
        Set-MiniPrompt $q
      }
      Invoke-JamesControl 'Hinweis zeigen'
      $el=Find-JamesElement '*Merken*unten rechts*' 'Text'
      $null=Find-JamesElement 'Markierte Stelle' 'Text'
      $null=Find-JamesElement '761' 'Text'
      $null=Find-JamesElement '468' 'Text'
      foreach($x in (Get-JamesTree)) {
        if ($x.Current.Name -like 'Lokale KI ·*' -or $x.Current.Name -like 'Einmal ausführen'){throw 'Lokales Modell oder Eingabe bei einfacher Beschriftung'}
      }
      Write-Host 'Direkter Hinweis erfolgreich' $Case $el.Current.Name
      Invoke-JamesControl 'Ändern'
    }
    if ($Case -eq 'gguf'){
      Set-MiniPrompt 'Wie lautet die sichtbare Ueberschrift des Ausflugsziels?'
      Invoke-JamesControl 'Hinweis zeigen'
      $null=Find-JamesElement 'Neuer Auftrag' 'Button' 265
      $el=Find-JamesElement '*Bergsee*' 'Text'
      if($el.Current.Name.TrimStart().StartsWith('[') -or $el.Current.Name.TrimStart().StartsWith('{')){
         throw 'Technische Modellantwort statt lesbarem Hinweis.'
      }
      $null=Find-JamesElement 'Lokale KI*' 'Text'
      Write-Host "GGUF-Fensterfrage im installierten James erfolgreich:" $el.Current.Name
    }
    exit 0
  }
  Open-JamesMini 'Zeige Merken'
  if ($env:EXPECT_DOCK -eq 'yes'){
    $original=(Get-JamesRoot).Current.BoundingRectangle
    Invoke-JamesControl 'Mini anheften'
    $small=(Get-JamesRoot).Current.BoundingRectangle
    if($small.Width -ge $original.Width -or $small.Width -lt 335){throw 'Kompakte Breite nicht korrekt'}
    Invoke-JamesControl 'Große Ansicht'
    $restored=(Get-JamesRoot).Current.BoundingRectangle
    if($restored -ne $original){throw "Fenster nicht wiederhergestellt. $original $restored"}
    Invoke-JamesControl 'Mini anheften'
    Send-TestKeys '{ESC}'
    Start-Sleep -Milliseconds 600
    if((Get-JamesRoot).Current.BoundingRectangle -ne $original){throw 'Layout nach Schließen falsch'}
    Write-Host 'Anheften, Lösen und Schließen erfolgreich' $small.Width $small.Height
    Open-JamesMini 'Zeige Merken'
  }
  Invoke-JamesControl 'Bedienen'
  Invoke-JamesControl 'Suchfolge'
  Invoke-JamesControl 'Eingabe vorbereiten'
  Invoke-JamesControl 'Einmal ausführen'
  $null=Find-JamesElement 'Text eingeben' 'Text'
  Invoke-JamesControl 'Einmal ausführen'
  Invoke-JamesControl 'Neuer Auftrag'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Tab, dann scrolle nach unten'
  Invoke-JamesControl 'Eingabe vorbereiten'
  Invoke-JamesControl 'Alle 2 Navigationsschritte ausführen'
  $null=Find-JamesElement 'Neuer Auftrag'
  Write-Host 'Übung und gemeinsame Navigation bestanden.'
  Invoke-JamesControl 'Mini schließen'
  $fixture=Start-Process -PassThru .\MiniFixture.exe
  Start-Sleep -Seconds 2
  Open-JamesMini 'Wie finde ich den Button Testziel?'
  Select-WindowTest
  Invoke-JamesControl 'Hinweis zeigen'
  $winhint=Find-JamesElement '*Schaltfläche*Testziel*' 'Text'
  Write-Host 'Windows-Bedienelement erfolgreich zugeordnet' $winhint.Current.Name
  Set-JamesFocus
  Invoke-JamesControl 'Im Fenster zeigen'
  $aqua=Get-RingCount
  Write-Host 'Türkise Pixel im nativen Zielring' $aqua
  $null=Find-JamesElement 'Weiter'
  if ($aqua -lt 85 -or (Get-Process -Id $fixture.Id).MainWindowTitle -ne 'Fenster-Test'){throw 'Lokaler Hinweis im Testfenster nicht verifiziert'}
  Write-Host 'Win32-Aufnahme, Erkennung und Markierung ohne Fremdeingabe bestanden.'
  Invoke-JamesControl 'Mini schließen'
  $fixture.Kill()
  $fixture=$null
  Set-Content -Encoding Ascii -Path MiniEditor.txt -Value "Hello from a local test fixture."
  $editor=Start-Process -PassThru notepad.exe -ArgumentList "$PWD\MiniEditor.txt"
  Start-Sleep -Seconds 2
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FitToScreen {
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window,int x,int y,int w,int h,bool refresh);
}
'@
  $size=[System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  [void][FitToScreen]::MoveWindow((Get-Process -Id $JamesPid).MainWindowHandle,8,8,[math]::Min(1010,$size.Width-16),[math]::Min(708,$size.Height-16),$true)
  Start-Sleep -Milliseconds 500
  Open-JamesMini 'Tippe Offline115'
  Select-WindowTest
  Invoke-JamesControl 'Bedienen'
  Invoke-JamesControl 'Eingabe vorbereiten'
  $before=Get-EditorText
  if($before -notlike '*Hello from a local test fixture.*' -or $before -like '*Offline115*'){throw 'Editor vor Freigabe nicht korrekt'}
  $editHandle=(Get-Process -Id $editor.Id).MainWindowHandle
  $approval=Find-JamesElement 'Einmal ausführen'
  $approval.SetFocus()
  Send-TestKeys ' '
  $null=Find-JamesElement 'Neuer Auftrag'
  if(([regex]::Matches((Get-EditorText),'Offline115')).Count -ne 1){throw 'Editor hat nicht exakt einmal geschrieben'}
  Write-Host 'Eine bestätigte Eingabe im Editor erfolgreich.'
  Invoke-JamesControl 'Neuer Auftrag'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Ende, dann Pos1'
  Invoke-JamesControl 'Eingabe vorbereiten'
  Invoke-ApprovalClick 'Alle 2 Navigationsschritte ausführen'
  $null=Find-JamesElement 'Neuer Auftrag'
  if([TestDocument]::Caret($editHandle) -gt 0){throw 'Pos1 hat die Einfuegemarke nicht korrekt versetzt'}
  Write-Host 'Gemeinsame Navigation im Editor erfolgreich.'
  Invoke-JamesControl 'Neuer Auftrag'
  $picture=Find-JamesElement 'Lokales Bild*' 'Image'
  $bounds=$picture.Current.BoundingRectangle
  $x=[int]($bounds.Left+$bounds.Width*0.52)
  $y=[int]($bounds.Top+$bounds.Height*0.55)
  Set-JamesFocus
  [System.Windows.Forms.Cursor]::Position=New-Object System.Drawing.Point($x,$y)
  Start-Sleep -Milliseconds 160
  [TestDocument]::ClickPreview()
  $null=Find-JamesElement 'Entfernen'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Klicke hier'
  Invoke-JamesControl 'Eingabe vorbereiten'
  if([TestDocument]::Caret($editHandle) -gt 0){throw 'Eingabe ohne Freigabe'}
  $old=Get-EditorText
  Invoke-ApprovalClick 'Einmal ausführen'
  $null=Find-JamesElement 'Neuer Auftrag'
  if([TestDocument]::Caret($editHandle) -eq 0 -or (Get-EditorText) -ne $old){throw 'Unpassender Klick im Editor'}
  Write-Host 'Bestätigter Mausklick auf markierte Position im Editor erfolgreich.'
  Invoke-JamesControl 'Neuer Auftrag'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Tippe ungewollt'
  Invoke-JamesControl 'Eingabe vorbereiten'
  Send-TestKeys '%{TAB}'
  if([TestDocument]::GetForegroundWindow() -ne $editHandle){throw 'Editor nicht aktiv'}
  Send-TestKeys 'NEU'
  Send-TestKeys '%{TAB}'
  if([TestDocument]::GetForegroundWindow() -ne (Get-Process -Id $JamesPid).MainWindowHandle){throw 'James nicht aktiv'}
  Invoke-ApprovalClick 'Einmal ausführen'
  $null=Find-JamesElement '*Fenster*geändert*' 'Text'
  $after=Get-EditorText
  if($after -like '*ungewollt*' -or $after -notlike '*NEU*'){throw 'Veraltete Freigabe nicht abgewiesen'}
  Write-Host "Geändertes Fenster hat die alte Freigabe verworfen."
  Invoke-JamesControl 'Vorschau laden'
  Set-MiniPrompt (('Pos1, dann Ende, dann '*5)+'Pos1, dann Ende')
  Invoke-JamesControl 'Eingabe vorbereiten'
  Invoke-ApprovalClick 'Alle 12 Navigationsschritte ausführen'
  for($i=0;$i -lt 50 -and [TestDocument]::GetForegroundWindow() -ne $editHandle;$i++){Start-Sleep -Milliseconds 20}
  if([TestDocument]::GetForegroundWindow() -ne $editHandle){throw 'Lange Folge wurde nicht gestartet'}
  Start-Sleep -Milliseconds 215
  Send-TestKeys 'Z'
  $null=Find-JamesElement '*Weitere Benutzereingabe*' 'Text' 8
  if([TestDocument]::GetForegroundWindow() -ne $editHandle -or (Get-EditorText) -notlike '*Z*'){throw 'Übernahme fehlgeschlagen'}
  Write-Host 'Lange Folge beim Übernehmen des Editors erfolgreich unterbrochen.'
  Set-JamesFocus
  Send-TestKeys '{ESC}'
} catch {
  Write-Host 'Aktueller Zustand der Test-App'
  Get-JamesTree | ForEach-Object { Write-Host $_.Current.ControlType.ProgrammaticName $_.Current.Name }
  throw
} finally {
  if ($fixture) { $fixture.Kill() }
  if ($editor) { $editor.Kill() }
}
