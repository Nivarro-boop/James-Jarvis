param([int]$JamesPid,[string]$Case)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms,System.Drawing,UIAutomationClient,UIAutomationTypes
$Shell=New-Object -ComObject WScript.Shell
function Set-JamesFocus {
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
  [StructLayout(LayoutKind.Sequential)] struct GUI { public int size,flags;public IntPtr active,focus,capture,menu,move,caret;public int l,t,r,b;}
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr handle, out int process);
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(int thread,ref GUI gui);
  [DllImport("user32.dll")] static extern bool GetLastInputInfo([In,Out]int[] data);
  public static void Diagnostic(IntPtr handle) {
    var thread=new System.Threading.Thread(()=>{
      var last="";
      var stamp=DateTime.UtcNow;
      for(int i=0;i<350;i++){
        var g=new GUI();g.size=Marshal.SizeOf(g);
        int process;
        GetGUIThreadInfo(GetWindowThreadProcessId(handle,out process),ref g);
        int[] input={8,0};
        GetLastInputInfo(input);
        var text=String.Format("front={0} editor={1} active={2} focus={3} last={4}",GetForegroundWindow(),handle,g.active,g.focus,input[1]);
        if(text!=last)Console.WriteLine("{0,6:0}ms {1}",(DateTime.UtcNow-stamp).TotalMilliseconds,text);
        last=text;
        System.Threading.Thread.Sleep(10);
      }
    });
    thread.IsBackground=true;
    thread.Start();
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
    Invoke-JamesControl 'Mini offline öffnen'
    $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
    if($Case -eq 'gguf'){
      $null=Find-JamesElement 'Lokale KI für freie Fragen' 'CheckBox'
      $field.SetFocus()
      Send-TestKeys 'Wie heisst die Schaltflaeche, mit der ich den Bergsee als Favoriten speichern kann?'
      Invoke-JamesControl 'Hinweis zeigen'
      $el=Find-JamesElement '*Merken*' 'Text' 265
      Write-Host "GGUF-Fensterfrage im installierten James erfolgreich:" $el.Current.Name
    } else {
      Write-Host 'Erststart offline ohne Konto erfolgreich.'
      if ((Test-Path speech.wav) -and (Get-Item speech.wav).Length -gt 1000) {
        Write-Host "Sprachdatei in Bytes" (Get-Item speech.wav).Length
        $proc=Get-CimInstance Win32_Process -Filter "name='msedgewebview2.exe'" | Where-Object { $_.ParentProcessId -eq $JamesPid }
        Write-Host "WebView registriert" ($null -ne $proc) "Test-Mikro" ($proc.CommandLine -like '*--use-fake-device-for-media-stream*' -and $true) "Sprachdatei" ($proc.CommandLine -like '*speech.wav*' -and $true) "Testprofil" ($proc.CommandLine -like '*dictation-test*' -and $true)
        Invoke-JamesControl 'Diktieren*'
        $null=Find-JamesElement 'Fertig'
        Start-Sleep -Milliseconds 3300
        Invoke-JamesControl 'Fertig'
        $null=Find-JamesElement 'Hinweis zeigen' 'Button' 255
        $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
        $name=$field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
        if (!$name.Trim()){throw 'Keine Sprache erkannt'}
        Write-Host 'Lokales Diktat' $name
      }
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
  Open-JamesMini 'Zeige Testziel'
  Select-WindowTest
  Invoke-JamesControl 'Hinweis zeigen'
  $null=Find-JamesElement 'Testziel' 'Text'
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
  Open-JamesMini 'Tippe Offline115'
  Select-WindowTest
  Invoke-JamesControl 'Bedienen'
  Invoke-JamesControl 'Eingabe vorbereiten'
  $before=Get-EditorText
  if($before -notlike '*Hello from a local test fixture.*' -or $before -like '*Offline115*'){throw 'Editor vor Freigabe nicht korrekt'}
  Set-JamesFocus
  $approval=Find-JamesElement 'Einmal ausführen'
  $approval.SetFocus()
  Write-Host "James" (Get-Process -Id $JamesPid).MainWindowHandle
  [TestDocument]::Diagnostic((Get-Process -Id $editor.Id).MainWindowHandle)
  Send-TestKeys ' '
  $null=Find-JamesElement 'Neuer Auftrag'
  if(([regex]::Matches((Get-EditorText),'Offline115')).Count -ne 1){throw 'Editor hat nicht exakt einmal geschrieben'}
  Write-Host 'Eine bestätigte Eingabe im Editor erfolgreich.'
  Invoke-JamesControl 'Neuer Auftrag'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Ende, dann Pos1'
  Invoke-JamesControl 'Eingabe vorbereiten'
  Set-JamesFocus
  Invoke-JamesControl 'Alle 2 Navigationsschritte ausführen'
  $null=Find-JamesElement 'Neuer Auftrag'
  Write-Host 'Gemeinsame Navigation im Editor erfolgreich.'
  Invoke-JamesControl 'Neuer Auftrag'
  $field=Find-JamesElement 'Was soll ich tun?' 'Edit'
  $field.SetFocus()
  Send-TestKeys 'Tippe ungewollt'
  Invoke-JamesControl 'Eingabe vorbereiten'
  if(!$Shell.AppActivate($editor.Id)){throw 'Editor nicht aktiv'}
  Start-Sleep -Milliseconds 300
  Send-TestKeys 'NEU'
  Set-JamesFocus
  Invoke-JamesControl 'Einmal ausführen'
  $null=Find-JamesElement '*Fenster*geändert*' 'Text'
  $after=Get-EditorText
  if($after -like '*ungewollt*' -or $after -notlike '*NEU*'){throw 'Veraltete Freigabe nicht abgewiesen'}
  Write-Host "Geändertes Fenster hat die alte Freigabe verworfen."
  Send-TestKeys '{ESC}'
} catch {
  Write-Host 'Aktueller Zustand der Test-App'
  Get-JamesTree | ForEach-Object { Write-Host $_.Current.ControlType.ProgrammaticName $_.Current.Name }
  throw
} finally {
  if ($fixture) { $fixture.Kill() }
  if ($editor) { $editor.Kill() }
}
