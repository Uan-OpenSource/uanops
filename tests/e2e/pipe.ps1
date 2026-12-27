# Hands lines on between the test runner in WSL and the test pipe of a Windows UanOps.
param([string]$Name)
$ErrorActionPreference = 'Stop'
$pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', $Name, [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
$pipe.Connect(30000)
$back = $pipe.CopyToAsync([Console]::OpenStandardOutput(), 4096)
$in = [Console]::OpenStandardInput()
$part = New-Object byte[] 65536
while (($n = $in.Read($part, 0, $part.Length)) -gt 0) { $pipe.Write($part, 0, $n); $pipe.Flush() }
$pipe.Dispose()
