//! Windows backends using Windows PowerShell 5.1 and installed OS cmdlets.
//! Scripts are fixed; user values are passed as process-local data, never
//! interpolated into a PowerShell command string.
use super::*;

fn powershell_json(
    script: &str,
    values: Value,
    stdin: Option<&str>,
    permissions: &OsPermissions,
) -> Result<Value> {
    let preamble = "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); [Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false); ";
    let mut args = json!({
        "program":"powershell.exe",
        "args":["-NoLogo","-NoProfile","-NonInteractive","-STA","-Command",format!("{preamble}{script}")],
        "env":values,"timeout_ms":30000,"max_output_bytes":MAX_BYTES
    });
    if let Some(stdin) = stdin {
        args["stdin"] = json!(stdin);
    }
    let out = process(
        "$process.run",
        args.as_object().context("PowerShell arguments")?,
        permissions,
    )?;
    if out["ok"] != true {
        bail!(
            "PowerShell failed: {} {}",
            out["errors"],
            out["data"]["stderr"]
        );
    }
    if out["data"]["truncated"] == true {
        bail!("PowerShell output too large or incomplete");
    }
    let text = out["data"]["stdout"]
        .as_str()
        .context("missing PowerShell output")?;
    Ok(
        serde_json::from_str(text.trim().trim_start_matches('\u{feff}'))
            .context("invalid PowerShell JSON output")?,
    )
}

/// Probe access to an existing path without reading, writing or creating it.
/// Windows sharing rules can also prevent opening an otherwise accessible path.
pub(super) fn access(path: &Path, mode: &str) -> Result<Value> {
    use std::os::windows::fs::OpenOptionsExt;

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const GENERIC_EXECUTE: u32 = 0x2000_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let desired_access = match mode {
        "read" => GENERIC_READ,
        "write" => GENERIC_WRITE,
        "execute" => GENERIC_EXECUTE,
        _ => bail!("invalid access mode"),
    };
    // BACKUP_SEMANTICS allows directory handles; it does not grant privileges.
    let result = fs::OpenOptions::new()
        .access_mode(desired_access)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path);
    match result {
        Ok(_) => Ok(json!(true)),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound
            ) || error.raw_os_error() == Some(32) =>
        {
            Ok(json!(false))
        }
        Err(error) => Err(error.into()),
    }
}

pub(super) fn hash(path: &Path, permissions: &OsPermissions) -> Result<Value> {
    if !fs::metadata(path)?.is_file() {
        bail!("hash requires a regular file");
    }
    powershell_json(
        r#"ConvertTo-Json -Compress -InputObject ((Get-FileHash -Algorithm SHA256 -LiteralPath $env:TET_OS_PATH).Hash.ToLowerInvariant())"#,
        json!({"TET_OS_PATH":path_text(path)?}),
        None,
        permissions,
    )
}

pub(super) fn query(name: &str, value: &Value, permissions: &OsPermissions) -> Result<Value> {
    let empty = json!({});
    match name {
        "$os.users" => powershell_json(
            r#"
            $rows = @(Get-LocalUser | Sort-Object Name | ForEach-Object {
                [pscustomobject]@{name=$_.Name; sid=$_.SID.Value; enabled=$_.Enabled; uid=$null; gid=$null; home=$null; shell=$null}
            })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$os.groups" => powershell_json(
            r#"
            $rows = @(Get-LocalGroup | Sort-Object Name | ForEach-Object {
                [pscustomobject]@{name=$_.Name; sid=$_.SID.Value; gid=$null; members=$null}
            })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$os.disks" => powershell_json(
            r#"
            $rows = @(Get-CimInstance -ClassName Win32_LogicalDisk | Where-Object { $null -ne $_.Size -and $null -ne $_.FreeSpace } | Sort-Object DeviceID | ForEach-Object {
                [pscustomobject]@{filesystem=$_.FileSystem; device=$_.DeviceID; total=[uint64]$_.Size; used=([uint64]$_.Size - [uint64]$_.FreeSpace); free=[uint64]$_.FreeSpace; mount=($_.DeviceID + '\')}
            })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$os.metrics" => powershell_json(
            r#"
            $os = Get-CimInstance -ClassName Win32_OperatingSystem
            $cpu = Get-CimInstance -ClassName Win32_Processor | Measure-Object -Property LoadPercentage -Average
            $row = [pscustomobject]@{loadavg=$null; meminfo=$null; cpu_count=[Environment]::ProcessorCount; cpu_load_percent=$cpu.Average; memory_total=([uint64]$os.TotalVisibleMemorySize * 1024); memory_free=([uint64]$os.FreePhysicalMemory * 1024)}
            ConvertTo-Json -Depth 4 -Compress -InputObject $row
        "#,
            empty,
            None,
            permissions,
        ),
        "$process.list" => powershell_json(
            r#"
            $rows = @(Get-Process | Sort-Object Id | ForEach-Object { [pscustomobject]@{pid=$_.Id; name=$_.ProcessName} })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$net.interfaces" => powershell_json(
            r#"
            $rows = @(Get-NetIPAddress | Group-Object InterfaceIndex | ForEach-Object {
                $group = $_.Group
                $addresses = @($group | ForEach-Object {
                    $family = if ([string]$_.AddressFamily -eq 'IPv4') { 'inet' } else { 'inet6' }
                    [pscustomobject]@{family=$family; local=$_.IPAddress; prefixlen=$_.PrefixLength}
                })
                [pscustomobject]@{ifindex=$group[0].InterfaceIndex; ifname=$group[0].InterfaceAlias; addr_info=$addresses}
            })
            ConvertTo-Json -Depth 6 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$service.list" => powershell_json(
            r#"
            $rows = @(Get-Service | Sort-Object Name | ForEach-Object { [pscustomobject]@{name=$_.Name; display_name=$_.DisplayName; status=[string]$_.Status} })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#,
            empty,
            None,
            permissions,
        ),
        "$service.status" | "$service.start" | "$service.stop" | "$service.restart" => {
            let args = arguments(value, &["name"])?;
            let service = string(&args, "name")?;
            if service.is_empty() {
                bail!("service name must not be empty");
            }
            // Exact service identity, not Get-Service's wildcard name matching.
            let select = r#"$found = @(Get-Service | Where-Object { [string]::Equals($_.Name, $env:TET_OS_SERVICE, [System.StringComparison]::OrdinalIgnoreCase) }); if ($found.Count -ne 1) { throw 'service not found' }; $service = $found[0]; "#;
            let command = match name {
                "$service.start" => "Start-Service -InputObject $service; ",
                "$service.stop" => "Stop-Service -InputObject $service; ",
                "$service.restart" => "Restart-Service -InputObject $service; ",
                _ => "",
            };
            let result = r#"$service.Refresh(); ConvertTo-Json -Depth 4 -Compress -InputObject ([pscustomobject]@{name=$service.Name; display_name=$service.DisplayName; status=[string]$service.Status})"#;
            powershell_json(
                &format!("{select}{command}{result}"),
                json!({"TET_OS_SERVICE":service}),
                None,
                permissions,
            )
        }
        "$os.open" => {
            let args = arguments(value, &["target"])?;
            let target = string(&args, "target")?;
            let target = if target.starts_with("https://") || target.starts_with("http://") {
                target.to_owned()
            } else {
                path_text(&absolute(&args, target)?)?
            };
            powershell_json(
                r#"Start-Process -FilePath $env:TET_OS_TARGET; ConvertTo-Json -Compress -InputObject $true"#,
                json!({"TET_OS_TARGET":target}),
                None,
                permissions,
            )
        }
        "$os.clipboard.read" => powershell_json(
            r#"
            $text = Get-Clipboard -Raw
            if ($null -eq $text) { $text = '' }
            ConvertTo-Json -Compress -InputObject ([string]$text)
        "#,
            empty,
            None,
            permissions,
        ),
        "$os.clipboard.write" => {
            let args = arguments(value, &["text"])?;
            powershell_json(
                r#"Set-Clipboard -Value ([Console]::In.ReadToEnd()); ConvertTo-Json -Compress -InputObject $true"#,
                empty,
                Some(string(&args, "text")?),
                permissions,
            )
        }
        "$os.notify" => {
            let args = arguments(value, &["title", "message"])?;
            let payload = json!({
                "title": string(&args, "title")?,
                "message": string(&args, "message")?,
            })
            .to_string();
            // Use the installed Windows desktop framework, with no external utility.
            // Keep the notification icon alive briefly so the shell can receive the
            // balloon request. The shell decides whether to display it.
            powershell_json(
                r#"
                if (-not [Environment]::UserInteractive) { throw 'an interactive desktop session is required' }
                Add-Type -AssemblyName System.Windows.Forms
                Add-Type -AssemblyName System.Drawing
                $data = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
                $icon = New-Object System.Windows.Forms.NotifyIcon
                try {
                    $icon.Icon = [System.Drawing.SystemIcons]::Information
                    $icon.Visible = $true
                    $icon.BalloonTipTitle = [string]$data.title
                    $icon.BalloonTipText = [string]$data.message
                    $icon.ShowBalloonTip(5000)
                    $watch = [System.Diagnostics.Stopwatch]::StartNew()
                    while ($watch.ElapsedMilliseconds -lt 6000) {
                        [System.Windows.Forms.Application]::DoEvents()
                        Start-Sleep -Milliseconds 100
                    }
                } finally {
                    $icon.Visible = $false
                    $icon.Dispose()
                }
                ConvertTo-Json -Compress -InputObject $true
            "#,
                empty,
                Some(&payload),
                permissions,
            )
        }
        _ => bail!("Windows backend is not implemented for {name}"),
    }
}

// The Shell owns Recycle Bin metadata and restoration. Do not manipulate its
// private $I/$R files, use localized verb labels, or restore by display name.
const TRASH_HELPERS: &str = r#"
    $shell = New-Object -ComObject Shell.Application
    $bin = $shell.NameSpace(10)
    if ($null -eq $bin) { throw 'Recycle Bin is unavailable' }
    function OriginalPath($item) {
        $directory = [string]$item.ExtendedProperty('System.Recycle.DeletedFrom')
        $name = [string]$item.ExtendedProperty('System.FileName')
        if ([string]::IsNullOrEmpty($directory) -or [string]::IsNullOrEmpty($name)) { return $null }
        if (-not ([IO.Path]::IsPathRooted($directory)) -or [IO.Path]::GetFileName($name) -cne $name -or $name -eq '.' -or $name -eq '..') { return $null }
        return [IO.Path]::Combine($directory, $name)
    }
    function FindTrashItem($id) {
        $current = $shell.NameSpace(10)
        if ($null -eq $current) { throw 'Recycle Bin is unavailable' }
        foreach ($item in $current.Items()) {
            if ([string]::Equals([string]$item.Path, $id, [StringComparison]::Ordinal)) { $item }
        }
    }
"#;

pub(super) fn trash_query(name: &str, value: &Value, permissions: &OsPermissions) -> Result<Value> {
    if name == "$fs.trash.list" {
        let script = format!(
            "{TRASH_HELPERS}{}",
            r#"
            $rows = @(foreach ($item in $bin.Items()) {
                $id = [string]$item.Path
                if ([string]::IsNullOrEmpty($id)) { continue }
                $date = $item.ExtendedProperty('System.Recycle.DateDeleted')
                $deleted = if ($date -is [DateTime]) { $date.ToUniversalTime().ToString('o') } else { $null }
                [pscustomobject]@{
                    id=$id; name=[string]$item.Name; original_path=(OriginalPath $item);
                    deleted_at=$deleted; is_dir=[bool]$item.IsFolder
                }
            })
            ConvertTo-Json -Depth 4 -Compress -InputObject $rows
        "#
        );
        return powershell_json(&script, json!({}), None, permissions);
    }
    let args = arguments(value, &["id"])?;
    let id = string(&args, "id")?;
    if id.is_empty() {
        bail!("restore ID must not be empty");
    }
    let script = format!(
        "{TRASH_HELPERS}{}",
        r#"
        $items = @(FindTrashItem $env:TET_OS_TRASH_ID)
        if ($items.Count -ne 1) { throw 'Recycle Bin ID not found or ambiguous' }
        $item = $items[0]
        $target = OriginalPath $item
        if ([string]::IsNullOrEmpty($target)) { throw 'original path is unavailable' }
        if (-not (Test-Path -LiteralPath ([IO.Path]::GetDirectoryName($target)) -PathType Container)) { throw 'original parent directory is unavailable' }
        if (Test-Path -LiteralPath $target) { throw 'restore destination already exists' }
        # Canonical Shell verb, independent of the desktop's display language.
        # Do not automatically approve any Shell conflict prompt.
        $null = $item.InvokeVerb('undelete')
        $watch = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 100
            $remaining = @(FindTrashItem $env:TET_OS_TRASH_ID)
            if ($remaining.Count -eq 0 -and (Test-Path -LiteralPath $target)) {
                ConvertTo-Json -Compress -InputObject $env:TET_OS_TRASH_ID
                return
            }
        } while ($watch.ElapsedMilliseconds -lt 10000)
        throw 'restore completion could not be confirmed; check the Recycle Bin and original path'
    "#
    );
    powershell_json(&script, json!({"TET_OS_TRASH_ID":id}), None, permissions)
}
