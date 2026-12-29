# Windows PowerShell 5.1. No network or driver switching. Use one fresh directory.
param([Parameter(Mandatory)][ValidateSet('prepare','native','gcl')][string]$Mode,
      [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference='Stop'
if($Out -match '\s'){throw 'Use a directory without spaces'}
$devices=@('0000:01:00.0','0000:21:00.0')
$root='C:\pearl-miner\work\experiments\v3-google-agent-opt'
$runner='E:\gpu-compute-lab\win\gcl_kmdf\gcl_run.exe'

$csc="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$files=@{
 'Transcript.cs'='8830BA25DAFF9B6D528012ACC389565208B407B6DB6E5289ACD31CBC41153AD2'
 'BenchAB.cs'='2EFCE876849F57C8EFFFFDB6873F77A41856555C4FBC119D8FB6396A9778CF16'
 'oracle-65536.txt'='70EE53D698EDA31860099AB91830548EE80A81FFE6D2F33D44BF43423E9C21A9'
 'build\chain_danusha_v7.dll'='6BE388C0D4816C396A6D8BF405452A37DF3EC830F357D7965E38B84394487775'
}

$expected=@(
 "FULL 0 1343488 CD49503BFFE53E5D5734239BCEF0BCF5F9FB18C9FC82C75AD701BDD172EB2A36",
 "FULL 1 1343488 03F862D1DD41FCCA49E83EF99CE3C4E3C8CC9ACD60D3CDD9022DA29683A7C245"
)

if($Mode -eq 'prepare'){
New-Item -ItemType Directory -Path $Out|Out-Null
foreach($gpu in 0,1){
$Pci=$devices[$gpu]
$dest="$Out\gpu$gpu"
New-Item $dest -ItemType Directory | Out-Null
foreach($f in $files.Keys){
 $copy=Join-Path $dest (Split-Path $f -Leaf)
 Copy-Item -LiteralPath "$root\$f" -Destination $copy
 if((Get-FileHash $copy).Hash -ne $files[$f]){throw "Fixture mismatch $f"}
}
# Omit hardwired NVML ordinal 0. No telemetry or power figures are used in results.
foreach($n in 'Transcript','BenchAB'){
 $src=Get-Content "$dest\$n.cs" -Raw
 if(!$src.Contains('0000:41:00.0')){throw 'PCI selector missing'}
 $src=$src.Replace('0000:41:00.0',$Pci)
 $src=$src -replace '(?s)IntPtr dev;\s*if\s*\(nvmlInit_v2\(\).*?throw new [^;]*;', ''
 if($n -eq 'Transcript'){
  $src=$src.Replace('var module=LoadLibrary','IntPtr dev = IntPtr.Zero; var module=LoadLibrary')
 }else{
  $src=$src -replace '(?m)^\s*nvmlDeviceGet\w+\(dev,[^;]*;', ''
  $src=$src.Replace('ulong e0, e1;', 'ulong e0 = 0, e1 = 0;')
 }
 if($n -eq 'BenchAB'){
  $insert=@'
        if(args.Length==4) {
            string key=args[3];
            if(File.Exists(key+".go"))throw new Exception("Stale gate");
            File.WriteAllText(key+"."+Pci.Substring(5,2)+".ready","ready");
            var wait=Stopwatch.StartNew();
            while(!File.Exists(key+".go")){
                if(wait.Elapsed.TotalSeconds>90)throw new TimeoutException("Peer missing");
                System.Threading.Thread.Sleep(1);
            }
        }
        long beginTicks=Stopwatch.GetTimestamp();
        var sw = Stopwatch.StartNew();
'@
  $src=$src.Replace('var sw = Stopwatch.StartNew();',$insert)
  $src=$src.Replace('sw.Stop();','sw.Stop(); long endTicks=Stopwatch.GetTimestamp(); Console.WriteLine("WINDOW "+Pci+" "+beginTicks+" "+endTicks+" "+Stopwatch.Frequency);')
  if(!$src.Contains('WINDOW ')){throw 'No timing markers'}
 }
 $methods=@'
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr GetModuleHandle(string name);
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    delegate int Current(out int device);
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    delegate int Bus(System.Text.StringBuilder buf,int len,int device);
    static void CheckDevice(string expected){
        IntPtr h=GetModuleHandle("nvcuda.dll");
        if(h==IntPtr.Zero) throw new Exception("CUDA module missing");
        var current=(Current)Marshal.GetDelegateForFunctionPointer(GetProcAddress(h,"cuCtxGetDevice"),typeof(Current));
        var bus=(Bus)Marshal.GetDelegateForFunctionPointer(GetProcAddress(h,"cuDeviceGetPCIBusId"),typeof(Bus));
        int id;var b=new System.Text.StringBuilder(64);
        if(current(out id)!=0 || bus(b,64,id)!=0 || b.ToString()!=expected)throw new Exception("Unexpected CUDA context "+b+" requested "+expected);
        Console.WriteLine("DEVICE "+id+" "+b);
    }
    static void WaitPair(string key,string pci) {
        File.WriteAllText(key+"."+pci.Substring(5,2)+".ready","ready");
        var sw=Stopwatch.StartNew();
        while(!File.Exists(key+".01.ready") || !File.Exists(key+".21.ready")){
            if(sw.Elapsed.TotalSeconds>90)throw new TimeoutException("Peer missing");
            System.Threading.Thread.Sleep(1);
        }
    }
'@
 $src=$src.Replace('static byte[] Hex(', $methods+"`n    static byte[] Hex(").Replace('private const string Pci', $methods+"`n    private const string Pci")
 if($n -eq 'Transcript'){
  $src=$src.Replace('var watch=Stopwatch.StartNew();','if(args.Length==6) WaitPair(args[5]+"."+i,"'+$Pci+'"); long beginTicks=Stopwatch.GetTimestamp();var watch=Stopwatch.StartNew();')
  $src=$src.Replace('watch.Stop();','watch.Stop();long endTicks=Stopwatch.GetTimestamp();CheckDevice("'+$Pci+'");Console.WriteLine("WINDOW '+$Pci+' "+beginTicks+" "+endTicks+" "+Stopwatch.Frequency);')
 }else{
  $src=$src.Replace('if(args.Length==4) {','CheckDevice(Pci);if(args.Length==4) {').Replace('sw.Stop(); long endTicks=Stopwatch.GetTimestamp();','sw.Stop(); long endTicks=Stopwatch.GetTimestamp();CheckDevice(Pci);')
 }
 Set-Content "$dest\$n.cs" -Value $src -Encoding UTF8
 & $csc /nologo /target:exe /platform:x64 /optimize+ "/out:$dest\$n.exe" "$dest\$n.cs"
 if($LASTEXITCODE){throw "Compile failed for $n"}
}

}
return
}
$hadPrevGcl6KmdfIndex = Test-Path Env:GCL6_KMDF_INDEX
$prevGcl6KmdfIndex = $env:GCL6_KMDF_INDEX
try {
$env:CUDA_DEVICE_ORDER='PCI_BUS_ID'
$env:CUDA_VISIBLE_DEVICES=$null
$dir=New-Item -ItemType Directory "$Out\$Mode"
$indices=@(-1,-1)
if($Mode -eq 'gcl'){
 $env:GCL6_KMDF_INDEX=$null
 $info=@(& $runner C:\Temp\cx_map45.exe)
 if($LASTEXITCODE -or $info.Count -ne 2){throw "unfiltered $info"}
 "default $info"|Add-Content "$dir\mapping.txt"
 foreach($k in 0,1){
  $env:GCL6_KMDF_INDEX="$k"
  $info=@(& $runner C:\Temp\cx_map45.exe)
  if($LASTEXITCODE -or $info.Count -ne 1 -or $info[0] -notmatch '^0 (0000:(?:01|21):00\.0)$'){throw "probe $k $info"}
  $idx=[array]::IndexOf($devices,$Matches[1])
  if($idx -lt 0){throw "unknown device"}
  $indices[$idx]=$k
  "KMDF $k $info"|Add-Content "$dir\mapping.txt"
 }
 if($indices -contains -1){throw 'duplicate PCI'}
}
foreach($gpu in 0,1){
 foreach($f in $files.Keys){
  if((Get-FileHash "$Out\gpu$gpu\$(Split-Path $f -Leaf)").Hash -ne $files[$f] -and $f -notlike '*.cs'){throw "unexpected $f"}
 }
 Get-FileHash "$Out\gpu$gpu\BenchAB.exe","$Out\gpu$gpu\Transcript.exe","$Out\gpu$gpu\chain_danusha_v7.dll" | Select-Object Path,Hash|Export-Csv "$dir\hashes.csv" -NoTypeInformation -Append
}
function Start-LocalTest($gpu,$name,$line,$id){
 $dest="$Out\gpu$gpu"
 $exe="$dest\$name.exe"
 $params="$dest\chain_danusha_v7.dll $line"
 if($Mode -eq 'gcl'){$params="$exe $params";$exe=$runner}
 if($Mode -eq 'gcl'){$env:GCL6_KMDF_INDEX=[string]$indices[$gpu]}
 $job=Start-Process $exe -ArgumentList $params -WorkingDirectory $dest -PassThru -NoNewWindow -RedirectStandardOutput "$dir\$id.out" -RedirectStandardError "$dir\$id.err"
 $null=$job.Handle
 return $job
}
function Complete-LocalTest($p,$id){
 $p.WaitForExit()
 if($p.ExitCode -ne 0){Get-Content "$dir\$id.err" -Tail 4;throw "Failure $id rc=$($p.ExitCode)"}
 $lines=Get-Content "$dir\$id.out"
 $gpu=[int]$id.Substring($id.Length-1)
 if(@($lines|Where-Object {$_ -like "DEVICE * $($devices[$gpu])"}).Count -ne 2){throw "Wrong device $id"}
 if($id -like 'gate*'){
   if((($lines|Where-Object {$_ -like 'FULL *'}) -join '|') -cne ($expected -join '|')){throw "Oracle mismatch $id"}
   "PASS $id"
 }else{
   if(@($lines|Where-Object {$_ -like 'WINDOW *'}).Count -ne 1 -or @($lines|Where-Object {$_ -like 'RESULT * n=32 *'}).Count -ne 1){throw "Missing result $id"}
   "$id "+(($lines|Where-Object {$_ -like 'RESULT *'}) -split ' tmac_s=')[1].Split(' ')[0]
 }
}
function Test-Oracle($round){
 foreach($gpu in 0,1){
   $id="gate-$round-$gpu"
   $p=Start-LocalTest $gpu Transcript "gate 15744 16384 65536" $id
   Complete-LocalTest $p $id
 }
}
function Test-Both($round){
 $pair=@()
 try {
   foreach($gpu in 0,1){$pair+=Start-LocalTest $gpu Transcript "gate 15744 16384 65536 $dir\$round" "gate-$round-$gpu"}
 } finally {foreach($p in $pair){$p.WaitForExit()}}
 foreach($gpu in 0,1){Complete-LocalTest $pair[$gpu] "gate-$round-$gpu"}
}
Test-Oracle before
Test-Both together
foreach($i in 0..2){
 foreach($gpu in @(($i%2),(1-($i%2)))){
   $id="solo-$i-$gpu"
   $p=Start-LocalTest $gpu BenchAB "8 32" $id
   Complete-LocalTest $p $id
 }
 $key="$dir\pair-$i"
 $pair=@()
 try {
   foreach($gpu in 0,1){$pair+=Start-LocalTest $gpu BenchAB "8 32 $key" "dual-$i-$gpu"}
   $timer=[Diagnostics.Stopwatch]::StartNew()
   while(!(Test-Path "$key.01.ready") -or !(Test-Path "$key.21.ready")){
     if($timer.Elapsed.TotalSeconds -gt 85 -or $pair[0].HasExited -or $pair[1].HasExited){throw "Pair warmup failed $i"}
     Start-Sleep -Milliseconds 25
   }
   [IO.File]::WriteAllText("$key.go",'start')
 } finally {
   foreach($p in $pair){$p.WaitForExit()}
 }
 foreach($gpu in 0,1){Complete-LocalTest $pair[$gpu] "dual-$i-$gpu"}
}
Test-Both pairedend
Test-Oracle after
} finally {
 if ($hadPrevGcl6KmdfIndex) {
  $env:GCL6_KMDF_INDEX = $prevGcl6KmdfIndex
 } else {
  Remove-Item Env:GCL6_KMDF_INDEX -ErrorAction SilentlyContinue
 }
}

