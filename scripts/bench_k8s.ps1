# Benchmarks one engine's Kubernetes on this PC and writes bench/k8s-<engine>.json.
#   scripts\bench_k8s.ps1 -Engine sasta     # a fresh cluster of -Nodes nodes in a data folder of its own
#   scripts\bench_k8s.ps1 -Engine docker    # Docker Desktop's cluster as it is (enable Kubernetes there first)
# Both start from `wsl --shutdown` (everything running in WSL stops), so only one engine's VM is alive at a time.
# All test objects live in the namespace `sasta-bench`, which is deleted at the end. Every kubectl call names its
# cluster, so no other cluster in the kubeconfig can be touched.
param([Parameter(Mandatory)][ValidateSet('sasta', 'docker')]$Engine, [int]$Nodes = 4, [int]$Pods = 20, [int]$Runs = 10)
$ErrorActionPreference = 'Continue'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'bench'; New-Item -ItemType Directory -Force $out | Out-Null
$sd = Join-Path $root 'target\release\docker.exe'
$dd = 'C:\Program Files\Docker\Docker\resources\bin\docker.exe'
$kubectl = 'C:\Program Files\Docker\Docker\resources\bin\kubectl.exe'

if ($Engine -eq 'sasta') {
    $env:RUST_DOCKER_VM_HOME = '/root/bench-k8s'   # its own containers and volumes: your cluster's data is not touched
    $config = Join-Path $env:TEMP 'sasta-bench-kubeconfig'
    $env:KUBECONFIG = $config
    $target = @('--kubeconfig', $config, '--context', 'sasta-docker')
    $ramNames = 'vmmem*', 'docker', 'docker-gui', 'sasta-udp-relay'
} else {
    Remove-Item Env:KUBECONFIG -ErrorAction SilentlyContinue
    $target = @('--context', 'docker-desktop')
    $ramNames = 'vmmem*', 'com.docker.*', 'Docker Desktop', 'docker-*'
}
function k { & $kubectl @target @args 2>$null }
function Mb {
    $b = 0; foreach ($p in Get-Process -ErrorAction SilentlyContinue) { if ($ramNames | Where-Object { $p.Name -like $_ }) { $b += $p.WorkingSet64 } }
    [math]::Round($b / 1MB)
}
function Ms($sb) { $w = [Diagnostics.Stopwatch]::StartNew(); & $sb | Out-Null; [math]::Round($w.Elapsed.TotalMilliseconds) }
function Median($a) { $s = @($a) | Sort-Object; $s[[int][math]::Floor($s.Count / 2)] }
function Wait-Cluster($want) {
    for ($i = 0; $i -lt 300; $i++) {
        $ready = @(k get nodes --no-headers --request-timeout=10s | Where-Object { ($_ -split '\s+')[1] -eq 'Ready' }).Count
        if ($ready -ge $want) {
            k -n kube-system rollout status deployment/coredns --timeout=2s | Out-Null
            if ($LASTEXITCODE -eq 0) { return $true }
        }
        Start-Sleep 1
    }
    $false
}

$manifest = Join-Path $env:TEMP 'sasta-bench-deploy.yaml'
@"
apiVersion: apps/v1
kind: Deployment
metadata: {name: web, namespace: sasta-bench}
spec:
  replicas: $Pods
  selector: {matchLabels: {app: web}}
  template:
    metadata: {labels: {app: web}}
    spec:
      terminationGracePeriodSeconds: 2
      containers: [{name: web, image: "nginx:alpine", imagePullPolicy: IfNotPresent, resources: {requests: {cpu: 5m, memory: 8Mi}}}]
"@ | Set-Content -Encoding ascii $manifest
function Up { k apply -f $manifest | Out-Null; k -n sasta-bench rollout status deployment/web --timeout=600s | Out-Null }
function Down { k -n sasta-bench delete deployment web --wait=true | Out-Null; k -n sasta-bench wait --for=delete pod -l app=web --timeout=300s | Out-Null }

function Start-Cluster { if ($Engine -eq 'docker') { Start-Process 'C:\Program Files\Docker\Docker\Docker Desktop.exe' } else { & $sd kubernetes enable *> $null } }
function Stop-Cluster { if ($Engine -eq 'docker') { & $dd desktop stop *> $null }; wsl --shutdown; Start-Sleep 10 }
Stop-Cluster
$base = Mb

# prepare: create (ours) or start (Docker Desktop's) the cluster and put the test image on every node
$create = $null
if ($Engine -eq 'sasta') { $create = [math]::Round((Ms { & $sd kubernetes enable --nodes $Nodes *> $null }) / 1000, 1) } else { Start-Cluster }
if (-not (Wait-Cluster $Nodes)) { throw "the cluster did not show $Nodes ready nodes" }
k create namespace sasta-bench | Out-Null
Up; Down
Stop-Cluster

# an existing cluster coming up from nothing, as after a restart of the PC. Right after a restart the API still
# shows the old state, so "usable" is when new pods really run.
$w = [Diagnostics.Stopwatch]::StartNew()
Start-Cluster
if (-not (Wait-Cluster $Nodes)) { throw "the cluster did not come back with $Nodes ready nodes" }
$ready = [math]::Round($w.Elapsed.TotalSeconds, 1)
Up
$usable = [math]::Round($w.Elapsed.TotalSeconds, 1)
Down

Start-Sleep 120   # let it settle
$version = k get nodes -o 'jsonpath={.items[0].status.nodeInfo.kubeletVersion}'
$otherPods = @(k get pods -A --no-headers | Where-Object { $_ -notmatch '^(kube-system|local-path-storage)\s' }).Count
$idle = Mb

Up
Start-Sleep 20
$loaded = Mb
$running = @(k -n sasta-bench get pods --no-headers | Where-Object { $_ -match 'Running' }).Count
Down
$ups = @(); $downs = @()
1..3 | ForEach-Object { $ups += Ms { Up }; $downs += Ms { Down } }

$single = 1..$Runs | ForEach-Object {
    $name = "p$_"
    $t = Ms { k -n sasta-bench run $name --image=nginx:alpine --restart=Never | Out-Null; k -n sasta-bench wait --for=condition=Ready "pod/$name" --timeout=120s | Out-Null }
    k -n sasta-bench delete pod $name --grace-period=1 --wait=false | Out-Null
    $t
}
$get = 1..15 | ForEach-Object { Ms { k get pods -A | Out-Null } }

k delete namespace sasta-bench --wait=true | Out-Null
Remove-Item $manifest -ErrorAction SilentlyContinue

$res = [ordered]@{
    engine = $Engine; date = (Get-Date -Format 'yyyy-MM-dd'); kubernetes = $version; nodes = $Nodes; pods = $running
    other_pods = $otherPods; base_ram_mb = $base; create_s = $create; ready_s = $ready; usable_s = $usable; idle_ram_mb = $idle; loaded_ram_mb = $loaded
    deploy_ms = $ups; deploy_median_ms = (Median $ups); remove_ms = $downs; remove_median_ms = (Median $downs)
    pod_start_ms = $single; pod_start_median_ms = (Median $single); get_pods_median_ms = (Median $get)
}
$res | ConvertTo-Json | Set-Content (Join-Path $out "k8s-$Engine.json") -Encoding utf8
$res | ConvertTo-Json

if ($Engine -eq 'sasta') {
    & $sd kubernetes reset *> $null
    Remove-Item $config, "$config.sasta-backup" -ErrorAction SilentlyContinue
} else {
    & $dd desktop stop *> $null
}
wsl --shutdown
