//! Background operations: everything that runs off the UI thread.
//!
//! The logic is ported from the original Tauri command layer, with Tauri's event
//! plumbing replaced by plain messages sent through an `mpsc` channel.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use softether_tray_lib::accounts::{self, AccountInput};
use softether_tray_lib::client_dir::{self, ClientCandidate, ClientSource};
use softether_tray_lib::settings::{self, Settings};
use softether_tray_lib::softether::{self, AccountDetail, DiagResult, NicInfo};
use softether_tray_lib::vpn::{self, Overview};

use super::strings::t;

fn tr(zh: &'static str, en: &'static str) -> String {
    softether_tray_lib::i18n::tr(zh, en).to_owned()
}

// ---------------------------------------------------------------------------
// Message channel
// ---------------------------------------------------------------------------

pub enum Action {
    Connect { name: String },
    Disconnect { name: String },
}

pub enum NicAction {
    Create { name: String, return_to_account: bool },
    Delete { name: String },
    Toggle { name: String, enabled: bool },
}

pub enum Msg {
    Polled(Overview),
    Refreshed(Result<Overview, String>),
    ActionDone { action: Action, result: Result<Overview, String> },
    ServiceDone { start: bool, result: Result<Overview, String> },
    SettingsSaved { generation: u64, result: Result<Settings, String> },
    AccountDetail {
        name: String,
        result: Result<AccountDetail, String>,
    },
    AccountSaved { original: Option<String>, result: Result<Overview, String> },
    AccountDeleted { name: String, result: Result<Overview, String> },
    NicDone { action: NicAction, result: Result<Arc<Vec<NicInfo>>, String> },
    DiagDone(Result<DiagResult, String>),
    AutoTarget(Option<String>),
    Candidates(Result<Vec<ClientCandidate>, String>),
    Validated { dir: String, result: Result<ClientCandidate, String> },
    Groups(Result<Vec<AccountGroup>, String>),
    Sources(Result<Vec<AccountSource>, String>),
    RoutesDone(Result<RouteReport, String>),
    AutostartLoaded(bool),
    AutostartSet { enabled: bool, result: Result<bool, String> },
    ClientSwitched {
        dir: String,
        source: String,
        connect_name: Option<String>,
        result: Result<(Overview, Settings), String>,
    },
    ShutdownDone,
    AutoStartServiceDone(Result<Overview, String>),
}

pub type Sender = std::sync::mpsc::Sender<Msg>;

/// Only one action that touches the client or its configuration runs at a time.
static OPERATION_LOCK: Mutex<()> = Mutex::new(());

pub fn begin_operation() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    OPERATION_LOCK
        .try_lock()
        .map_err(|_| t("common.busy").to_owned())
}

pub fn lock_operation() -> std::sync::MutexGuard<'static, ()> {
    OPERATION_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------
// Serialisable view models formerly declared in main.rs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSource {
    pub dir: String,
    pub accounts: usize,
    pub current: bool,
    pub source: ClientSource,
}

#[derive(Debug, Clone)]
pub struct AccountGroup {
    pub dir: String,
    pub label: String,
    pub current: bool,
    pub source: ClientSource,
    pub accounts: Vec<client_dir::StaticAccount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteCheck {
    pub subnet: String,
    pub state: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteReport {
    pub iface: String,
    pub checks: Vec<RouteCheck>,
    pub summary: String,
}

// ---------------------------------------------------------------------------
// Settings validation / persistence
// ---------------------------------------------------------------------------

pub fn validate_client_choice(settings: &Settings) -> Result<(), String> {
    let source = settings
        .client_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(source) = source else { return Ok(()) };
    let parsed = ClientSource::parse(source).ok_or_else(|| {
        if softether_tray_lib::i18n::is_en() {
            format!("Unknown client source: {source}")
        } else {
            format!("未知的客户端来源：{source}")
        }
    })?;
    let dir = settings
        .vpn_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match parsed {
        ClientSource::Bundled => Ok(()),
        ClientSource::Detected => {
            if dir.is_none() {
                return Err(if softether_tray_lib::i18n::is_en() {
                    "A detected directory is selected; choose a specific directory first.".to_owned()
                } else {
                    "已选择「搜索到的目录」，请先挑一个具体目录".to_owned()
                });
            }
            Ok(())
        }
        ClientSource::Custom => {
            if dir.is_none() {
                return Err(if softether_tray_lib::i18n::is_en() {
                    "A custom directory is selected; enter a path.".to_owned()
                } else {
                    "已选择「自己指定目录」，请填写路径".to_owned()
                });
            }
            Ok(())
        }
    }
}

pub fn apply_client_choice(settings: &mut Settings, dir: &str, source: Option<&str>) {
    let parsed = source
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(ClientSource::parse)
        .unwrap_or_else(|| client_dir::derive_source(dir));
    settings.client_source = Some(parsed.as_str().to_string());
    settings.vpn_dir = match parsed {
        ClientSource::Bundled => None,
        _ => Some(dir.to_string()),
    };
}

pub fn prepare_settings(settings: Settings) -> Result<Settings, String> {
    for subnet in &settings.routes.subnets {
        settings::validate_subnet(subnet)?;
    }
    settings::validate_mtu(settings.routes.mtu)?;
    validate_client_choice(&settings)?;
    let normalized = settings.normalized();
    normalized.save()?;
    Ok(normalized)
}

// ---------------------------------------------------------------------------
// Overview / connect / disconnect / service
// ---------------------------------------------------------------------------

pub fn refresh_overview(settings: &Settings, fresh: bool) -> Result<Overview, String> {
    Ok(if fresh {
        vpn::read_overview_fresh(settings)
    } else {
        vpn::read_overview(settings)
    })
}

/// Connect one profile, wait for the tunnel, then install routes through the
/// privileged helper. Ported verbatim from the old command layer.
pub fn do_connect(settings: &Settings, name: &str) -> Result<Overview, String> {
    accounts::validate_name(name)?;
    if vpn::start_service(settings)? {
        vpn::mark_managed();
    }
    let current = vpn::account_snapshot(settings, name);
    let already = current.as_ref().map(|snap| snap.connected).unwrap_or(false);
    let stuck = current
        .as_ref()
        .map(|snap| {
            !snap.connected && softether_tray_lib::softether::status_is_connecting(&snap.state)
        })
        .unwrap_or(false);

    if stuck {
        let _ = settings::vpncmd(settings, settings::VpncmdAuth::Plain, &["AccountDisconnect", name]);
        std::thread::sleep(std::time::Duration::from_millis(300));
    }

    if !already {
        let output = settings::vpncmd(
            settings,
            settings::VpncmdAuth::Plain,
            &["AccountConnect", name],
        )?;
        if !softether_tray_lib::softether::text_says_success(&output.stdout) {
            return Err(vpn::last_error(&output.stdout));
        }
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut last_state = String::new();
    let mut connected = already;
    while !connected && std::time::Instant::now() < deadline {
        match vpn::account_snapshot(settings, name) {
            Some(snap) if snap.connected => {
                connected = true;
                break;
            }
            Some(snap) => last_state = snap.state,
            None => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if !connected {
        let _ = settings::vpncmd(settings, settings::VpncmdAuth::Plain, &["AccountDisconnect", name]);
        return Err(connect_timeout_error(name, &last_state));
    }

    let overview = vpn::read_overview_fresh(settings);
    if let Some(iface) = overview.iface.clone() {
        let need_lease = overview.iface_ipv4.is_none();
        let output = if settings::privileged_helper().is_some() {
            let nets = settings.routes.subnets.join(",");
            let mtu = settings.routes.mtu.to_string();
            let mut args = vec!["connect", iface.as_str(), mtu.as_str(), nets.as_str()];
            if need_lease {
                args.push("--lease");
            }
            settings::run_helper(&args).map_err(|e| decorate_net_error(e, &iface, need_lease))?
        } else {
            let script = settings::connect_routes_script(&iface, &settings.routes, need_lease)?;
            settings::run_privileged(&script).map_err(|e| decorate_net_error(e, &iface, need_lease))?
        };
        let after = vpn::read_overview_fresh(settings);
        if after.iface_ipv4.is_none() {
            let hint = if settings::has_dhcp_client() {
                if softether_tray_lib::i18n::is_en() {
                    format!(
                        "Virtual adapter {iface} still has no IPv4 address (DHCP did not respond). \
                         Enable the Virtual DHCP Server on the server HUB, or assign a static address and retry."
                    )
                } else {
                    format!(
                        "虚拟网卡 {iface} 仍未拿到 IPv4（DHCP 没有响应）。请在服务端 HUB 上启用 \
                         「虚拟 DHCP 服务器」，或手动配置静态地址后重试"
                    )
                }
            } else if softether_tray_lib::i18n::is_en() {
                format!(
                    "Virtual adapter {iface} has no IPv4 address and no dhclient/dhcpcd is available. \
                     Install a DHCP client (e.g. sudo apt install isc-dhcp-client) or assign a static address to {iface}."
                )
            } else {
                format!(
                    "虚拟网卡 {iface} 未拿到 IPv4，且系统没有 dhclient/dhcpcd 可用。\
                     请先安装 DHCP 客户端（如 sudo apt install isc-dhcp-client），\
                     或手动为 {iface} 配置静态地址"
                )
            };
            return Err(hint);
        }
        if output.contains("NO_GATEWAY") {
            return Err(if softether_tray_lib::i18n::is_en() {
                format!("Cannot determine the tunnel gateway for {iface}; routes were not installed.")
            } else {
                format!("无法确定 {iface} 的隧道网关，路由未下发")
            });
        }
        let _ = output;
    } else {
        let mut overview = overview;
        overview.route_warnings.push(tr(
            "隧道已建立，但未找到虚拟网卡，网段路由未下发。请确认账户绑定的虚拟网卡已创建并启用",
            "The tunnel is up, but no virtual adapter was found, so no subnet routes were installed. Make sure the adapter bound to this profile exists and is enabled.",
        ));
        return Ok(overview);
    }
    Ok(vpn::read_overview_fresh(settings))
}

fn connect_timeout_error(name: &str, last_state: &str) -> String {
    let state = last_state.trim();
    if softether_tray_lib::i18n::is_en() {
        if state.is_empty() {
            format!(
                "Timed out waiting for \"{name}\" to connect, and the client reported no session state. \
                 Check the client log and whether the server is reachable."
            )
        } else {
            format!(
                "Timed out waiting for \"{name}\" to connect: the client is stuck at \"{state}\" and keeps retrying. \
                 That usually means a wrong password, an unknown user or HUB name, or a server-side limit — \
                 check the profile and the client log."
            )
        }
    } else if state.is_empty() {
        format!(
            "等待「{name}」建立隧道超时，客户端也没有给出会话状态。\
             请查看客户端日志，并确认服务器地址可达"
        )
    } else {
        format!(
            "等待「{name}」建立隧道超时：客户端一直卡在「{state}」并反复重试。\
             多半是密码不对、用户名或 HUB 名称写错，或者服务端限制了这个账号——\
             请核对配置并查看客户端日志"
        )
    }
}

fn decorate_net_error(message: String, iface: &str, need_lease: bool) -> String {
    if message.contains("NO_ADDRESS") {
        return if softether_tray_lib::i18n::is_en() {
            format!(
                "Virtual adapter {iface} has no IPv4 address, so no tunnel gateway could be derived \
                 and routes were not installed. DHCP did not deliver a lease: enable the Virtual \
                 DHCP Server on the server HUB, or assign a static address to {iface}."
            )
        } else {
            format!(
                "虚拟网卡 {iface} 没有 IPv4 地址，推不出隧道网关，路由未下发。\
                 DHCP 没要来地址：请在服务端 HUB 上启用「虚拟 DHCP 服务器」，\
                 或手动为 {iface} 配置静态地址"
            )
        };
    }
    if message.contains("NO_GATEWAY") {
        return if softether_tray_lib::i18n::is_en() {
            format!(
                "Cannot determine the tunnel gateway for {iface}, so routes were not installed. \
                 Check that the adapter has an address and a route on it (`ip -4 route show dev {iface}`)."
            )
        } else {
            format!(
                "无法确定 {iface} 的隧道网关，路由未下发。\
                 请确认网卡上有地址和路由（`ip -4 route show dev {iface}`）"
            )
        };
    }
    decorate_dhcp_error(message, iface, need_lease)
}

fn decorate_dhcp_error(message: String, iface: &str, need_lease: bool) -> String {
    if need_lease && !settings::has_dhcp_client() {
        if softether_tray_lib::i18n::is_en() {
            format!(
                "{message}\nNo dhclient/dhcpcd is available, so {iface} cannot get an IP. \
                 Install a DHCP client (sudo apt install isc-dhcp-client) or assign a static address to {iface}."
            )
        } else {
            format!(
                "{message}\n系统没有 dhclient/dhcpcd，{iface} 拿不到 IP。\
                 请安装 DHCP 客户端（sudo apt install isc-dhcp-client），或手动为 {iface} 配静态地址"
            )
        }
    } else {
        message
    }
}

pub fn do_disconnect(settings: &Settings, name: &str) -> Result<Overview, String> {
    accounts::validate_name(name)?;
    let output = settings::vpncmd(
        settings,
        settings::VpncmdAuth::Plain,
        &["AccountDisconnect", name],
    )?;
    let acceptable = softether_tray_lib::softether::disconnect_acceptable(&output.stdout);
    if !acceptable {
        return Err(vpn::last_error(&output.stdout));
    }
    if let Some(iface) = vpn::read_overview_fresh(settings).iface {
        if settings::needs_disconnect_cleanup(&iface, settings.routes.dhcp) {
            let result = if settings::privileged_helper().is_some() {
                let nets = settings.routes.subnets.join(",");
                let mut args = vec!["cleanup", iface.as_str(), nets.as_str()];
                if settings.routes.dhcp {
                    args.push("--flush");
                }
                settings::run_helper(&args)
            } else {
                settings::disconnect_routes_script(&iface, &settings.routes.subnets, settings.routes.dhcp)
                    .and_then(|script| settings::run_privileged(&script))
            };
            if let Err(err) = result {
                eprintln!(
                    "{}",
                    if softether_tray_lib::i18n::is_en() {
                        format!("Post-disconnect route cleanup did not finish: {err}")
                    } else {
                        format!("断开后的路由清理未完成: {err}")
                    }
                );
            }
        }
    }
    Ok(vpn::read_overview_fresh(settings))
}

pub fn start_service(settings: &Settings) -> Result<Overview, String> {
    if vpn::start_service(settings)? {
        vpn::mark_managed();
    }
    Ok(vpn::read_overview_fresh(settings))
}

pub fn stop_service(settings: &Settings) -> Result<Overview, String> {
    let overview = vpn::read_overview_fresh(settings);
    if let Some(name) = vpn::active_account(settings, &overview.accounts) {
        let _ = do_disconnect(settings, &name);
    }
    vpn::stop_service(settings, Some(120))?;
    vpn::clear_managed();
    Ok(vpn::read_overview_fresh(settings))
}

pub fn shutdown_client(settings: &Settings) {
    if vpn::service_running() {
        let overview = vpn::read_overview_fresh(settings);
        if let Some(name) = vpn::active_account(settings, &overview.accounts) {
            let _ = do_disconnect(settings, &name);
        }
    }
    if settings.stop_client_on_exit && vpn::managed_by_app() && vpn::service_running() {
        let _ = vpn::stop_service(settings, Some(20));
        vpn::clear_managed();
    }
}

// ---------------------------------------------------------------------------
// Client directory switching and profiles from other clients
// ---------------------------------------------------------------------------

pub fn switch_client_dir(
    current: &Settings,
    dir: &str,
    source: Option<&str>,
) -> Result<(Overview, Settings), String> {
    let was_running = vpn::service_running();
    if was_running {
        vpn::stop_service(current, Some(60))?;
    }
    let mut next = current.clone();
    apply_client_choice(&mut next, dir, source);
    validate_client_choice(&next)?;
    let next = prepare_settings(next)?;
    if vpn::start_service(&next)? {
        vpn::mark_managed();
    }
    Ok((vpn::read_overview_fresh(&next), next))
}

pub fn connect_in_client(
    current: &Settings,
    dir: &str,
    name: &str,
    source: Option<&str>,
) -> Result<(Overview, Settings), String> {
    if vpn::service_running() {
        vpn::stop_service(current, Some(60))?;
    }
    let mut next = current.clone();
    apply_client_choice(&mut next, dir, source);
    validate_client_choice(&next)?;
    let next = prepare_settings(next)?;
    let overview = do_connect(&next, name)?;
    Ok((overview, next))
}

// ---------------------------------------------------------------------------
// Accounts / NICS
// ---------------------------------------------------------------------------

pub fn save_account_flow(
    settings: &Settings,
    original: Option<&str>,
    input: &AccountInput,
) -> Result<Overview, String> {
    accounts::save_account(original, input, settings)?;
    Ok(vpn::read_overview_fresh(settings))
}

pub fn delete_account_flow(
    settings: &mut Settings,
    name: &str,
) -> Result<(Overview, Option<Settings>), String> {
    let mut updated = None;
    if settings.active_account.as_deref() == Some(name) {
        settings.active_account = None;
        let saved = prepare_settings(settings.clone())?;
        *settings = saved.clone();
        updated = Some(saved);
    }
    accounts::delete_account(settings, name)?;
    Ok((vpn::read_overview_fresh(settings), updated))
}

pub fn create_nic_flow(settings: &Settings, name: &str) -> Result<Arc<Vec<NicInfo>>, String> {
    accounts::create_nic(settings, name)?;
    Ok(vpn::read_overview_fresh(settings).nics)
}

pub fn delete_nic_flow(settings: &Settings, name: &str) -> Result<Arc<Vec<NicInfo>>, String> {
    accounts::delete_nic(settings, name)?;
    Ok(vpn::read_overview_fresh(settings).nics)
}

pub fn set_nic_enabled_flow(
    settings: &Settings,
    name: &str,
    enabled: bool,
) -> Result<Arc<Vec<NicInfo>>, String> {
    accounts::set_nic_enabled(settings, name, enabled)?;
    Ok(vpn::read_overview_fresh(settings).nics)
}

// ---------------------------------------------------------------------------
// Client directory discovery
// ---------------------------------------------------------------------------

static CLAIM_TRIED: AtomicBool = AtomicBool::new(false);

fn ensure_config_readable(dir: &str) {
    let path = Path::new(dir).join("vpn_client.config");
    if std::fs::File::open(&path).and_then(|mut file| file.read(&mut [0])).is_ok() || !path.exists() {
        return;
    }
    if CLAIM_TRIED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = settings::run_helper_with_timeout(&["claim-config", dir], Some(5));
}

pub fn account_sources(settings: &Settings) -> Vec<AccountSource> {
    let current = client_dir::resolve(
        settings
            .client_source
            .as_deref()
            .and_then(ClientSource::parse),
        settings.vpn_dir.as_deref(),
    )
    .ok()
    .map(|resolved| settings::path_display(&resolved.dir));

    client_dir::account_candidates(settings.vpn_dir.as_deref())
        .into_iter()
        .map(|candidate| AccountSource {
            accounts: client_dir::account_count(Path::new(&candidate.dir)),
            current: current.as_deref() == Some(candidate.dir.as_str()),
            source: candidate.source,
            dir: candidate.dir,
        })
        .collect()
}

pub fn client_account_groups(settings: &Settings) -> Vec<AccountGroup> {
    let current = client_dir::resolve(
        settings
            .client_source
            .as_deref()
            .and_then(ClientSource::parse),
        settings.vpn_dir.as_deref(),
    )
    .ok()
    .map(|resolved| settings::path_display(&resolved.dir));

    client_dir::account_candidates(settings.vpn_dir.as_deref())
        .into_iter()
        .filter(|candidate| candidate.usable)
        .filter_map(|candidate| {
            ensure_config_readable(&candidate.dir);
            let path = Path::new(&candidate.dir);
            let accounts = client_dir::accounts_in(path);
            if accounts.is_empty() {
                return None;
            }
            let label = match candidate.source {
                ClientSource::Bundled => t("client.bundledTitle").to_owned(),
                _ => path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| candidate.dir.clone()),
            };
            Some(AccountGroup {
                current: current.as_deref() == Some(candidate.dir.as_str()),
                source: candidate.source,
                label,
                dir: candidate.dir,
                accounts,
            })
        })
        .collect()
}

pub fn list_client_candidates(settings: &Settings) -> Result<Vec<ClientCandidate>, String> {
    Ok(client_dir::candidates(settings.vpn_dir.as_deref()))
}

pub fn validate_client_dir(dir: &str) -> Result<ClientCandidate, String> {
    let trimmed = dir.trim().to_string();
    if trimmed.is_empty() {
        return Err(tr("请先填写目录路径", "Enter a directory path first."));
    }
    let path = PathBuf::from(&trimmed);
    let mut candidate = client_dir::inspect(&path, ClientSource::Custom);
    if !path.is_dir() {
        candidate.usable = false;
        candidate.problem = Some(tr("目录不存在", "Directory does not exist"));
        candidate.version = None;
    }
    Ok(candidate)
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

pub fn diag_default_target(settings: &Settings) -> Option<String> {
    let overview = vpn::read_overview(settings);
    overview.iface.as_deref().and_then(settings::interface_gateway)
}

pub fn verify_routes(settings: &Settings) -> Result<RouteReport, String> {
    let overview = vpn::read_overview_fresh(settings);
    let iface = overview
        .iface
        .clone()
        .ok_or_else(|| tr("没有找到虚拟网卡，请先连接 VPN", "No virtual adapter found. Connect the VPN first."))?;
    if overview.iface_ipv4.is_none() {
        return Err(if softether_tray_lib::i18n::is_en() {
            format!("Virtual adapter {iface} has no IPv4 address yet. Connect the VPN first.")
        } else {
            format!("虚拟网卡 {iface} 还没有 IPv4 地址，请先连接 VPN")
        });
    }
    let subnets = settings.routes.subnets.clone();
    if subnets.is_empty() {
        return Err(tr(
            "设置里没有配置任何网段，先添加要经 VPN 访问的内网网段",
            "No subnets are configured. Add the intranet subnets that should go through the VPN first.",
        ));
    }
    let nets_arg = subnets.join(",");
    let raw = if settings::privileged_helper().is_some() {
        settings::run_helper(&["probe", iface.as_str(), nets_arg.as_str()])?
    } else {
        let script = format!(
            "iface={iface}\nnets={nets_arg}\n\
             gw=$(ip -4 route show default dev $iface 2>/dev/null | awk '/via/ {{for (i = 1; i <= NF; i++) if ($i == \"via\") {{print $(i + 1); exit}}}}')\n\
             [ -n \"$gw\" ] || gw=$(ip -4 route show dev $iface | awk '/proto kernel/ && / src / {{print $1; exit}}' | cut -d/ -f1 | awk -F. 'BEGIN{{OFS=\".\"}} NF==4{{$4=1; print}}')\n\
             [ -n \"$gw\" ] || {{ echo NO_GATEWAY >&2; exit 3; }}\n\
             tunnel=0\n\
             if ping -c 1 -W 2 -I $iface $gw >/dev/null 2>&1; then tunnel=1; echo 'TUNNEL up'; else echo 'TUNNEL down'; fi\n\
             IFS=,; set -- $nets\n\
             for net in \"$@\"; do\n\
             if ip -4 route get \"${{net%%/*}}\" 2>/dev/null | grep -q \"dev $iface\"; then\n\
             if [ \"$tunnel\" -eq 1 ]; then echo \"OK $net\"; else echo \"DEAD $net\"; fi\n\
             else echo \"NOROUTE $net\"; fi\n\
             done"
        );
        settings::run_privileged(&script)?
    };
    let mut checks = Vec::new();
    let mut tunnel_up = true;
    for line in raw.lines() {
        let line = line.trim();
        if line == "TUNNEL down" {
            tunnel_up = false;
        } else if line == "TUNNEL up" {
            tunnel_up = true;
        } else if let Some(rest) = line.strip_prefix("OK ") {
            checks.push(RouteCheck {
                subnet: rest.to_string(),
                state: "ok".into(),
                detail: tr("路由生效，流量经 VPN 转发", "Route is active; traffic is forwarded through the VPN"),
            });
        } else if let Some(rest) = line.strip_prefix("NOROUTE ") {
            checks.push(RouteCheck {
                subnet: rest.to_string(),
                state: "noRoute".into(),
                detail: tr("流量没走 VPN，被物理网卡接走了", "Traffic is not using the VPN and is leaving via the physical adapter"),
            });
        } else if let Some(rest) = line.strip_prefix("DEAD ") {
            checks.push(RouteCheck {
                subnet: rest.to_string(),
                state: "dead".into(),
                detail: tr("路由在，但隧道那侧没有响应", "The route exists, but the tunnel side does not respond"),
            });
        }
    }
    if checks.is_empty() {
        return Err(if softether_tray_lib::i18n::is_en() {
            format!("No verification results were returned: {}", raw.trim())
        } else {
            format!("没有拿到验证结果：{}", raw.trim())
        });
    }
    let ok = checks.iter().filter(|c| c.state == "ok").count();
    let bad = checks.len() - ok;
    let summary = if !tunnel_up {
        tr("隧道不通：网关无响应，先检查连接状态", "Tunnel is down: the gateway does not respond; check the connection first")
    } else if bad == 0 {
        if softether_tray_lib::i18n::is_en() {
            format!("Routes for all {ok} subnets are active")
        } else {
            format!("{ok} 个网段的路由全部生效")
        }
    } else if softether_tray_lib::i18n::is_en() {
        format!("{ok} subnet(s) OK, {bad} with problems")
    } else {
        format!("{ok} 个正常，{bad} 个有问题")
    };
    Ok(RouteReport {
        iface,
        checks,
        summary,
    })
}

// ---------------------------------------------------------------------------
// Autostart (XDG desktop entry, kept compatible with the old plugin file name)
// ---------------------------------------------------------------------------

fn autostart_path() -> Option<PathBuf> {
    settings::dirs_home().map(|home| home.join(".config/autostart/SoftEther Tray.desktop"))
}

pub fn autostart_enabled() -> bool {
    autostart_path().is_some_and(|path| path.is_file())
}

pub fn set_autostart(enabled: bool) -> Result<bool, String> {
    let path = autostart_path()
        .ok_or_else(|| tr("无法确定主目录", "Cannot determine the home directory"))?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = path.parent().expect("autostart path has parent");
        std::fs::create_dir_all(dir).map_err(|e| {
            if softether_tray_lib::i18n::is_en() {
                format!("Failed to enable launch at login: {e}")
            } else {
                format!("开启开机自启动失败: {e}")
            }
        })?;
        let data = format!(
            "[Desktop Entry]\nType=Application\nVersion=1.0\nName=SoftEther Tray\nComment=SoftEther Tray startup script\nExec=\"{}\" --hidden\nStartupNotify=false\nTerminal=false\n",
            exe.display()
        );
        std::fs::write(&path, data).map_err(|e| {
            if softether_tray_lib::i18n::is_en() {
                format!("Failed to enable launch at login: {e}")
            } else {
                format!("开启开机自启动失败: {e}")
            }
        })?;
    } else if let Err(error) = std::fs::remove_file(&path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(if softether_tray_lib::i18n::is_en() {
                format!("Failed to disable launch at login: {error}")
            } else {
                format!("关闭开机自启动失败: {error}")
            });
        }
    }
    Ok(autostart_enabled())
}

pub fn open_path(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map_err(|e| {
            if softether_tray_lib::i18n::is_en() {
                format!("Cannot open {}: {e}", path.display())
            } else {
                format!("无法打开 {}: {e}", path.display())
            }
        })?;
    Ok(())
}

pub fn open_dir(path: &str) -> Result<(), String> {
    let dir = Path::new(path);
    if !dir.is_dir() {
        return Err(if softether_tray_lib::i18n::is_en() {
            format!("Not a directory: {}", dir.display())
        } else {
            format!("不是有效的目录: {}", dir.display())
        });
    }
    open_path(dir)
}

// ---------------------------------------------------------------------------
// Thread spawning helpers
// ---------------------------------------------------------------------------

pub fn spawn_job<F>(waker: cpui::Waker, tx: Sender, job: F)
where
    F: FnOnce() -> Msg + Send + 'static,
{
    let _ = std::thread::Builder::new()
        .name("softether-tray-job".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            let message = job();
            let _ = tx.send(message);
            waker.wake();
        });
}

/// Long-running poll of the client status for the tray and the window.
pub fn spawn_poller<F>(
    settings: Arc<Mutex<Settings>>,
    tx: Sender,
    wake: F,
) -> std::thread::JoinHandle<()>
where
    F: Fn() + Send + Sync + 'static,
{
    std::thread::Builder::new()
        .name("softether-tray-poll".into())
        .stack_size(512 * 1024)
        .spawn(move || loop {
            let snapshot = settings.lock().map(|s| s.clone()).unwrap_or_default();
            let overview = vpn::read_overview(&snapshot);
            if tx.send(Msg::Polled(overview)).is_err() {
                return;
            }
            wake();
            std::thread::sleep(std::time::Duration::from_secs(2));
        })
        .expect("spawn poller")
}

pub fn spawn_signal_watcher(
    requested: &'static AtomicBool,
    wake: impl Fn() + Send + Sync + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("softether-tray-signal".into())
        .stack_size(256 * 1024)
        .spawn(move || loop {
            if requested.swap(false, Ordering::SeqCst) {
                wake();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        });
}

// Keep `softether` imported for AccountDetail re-export use and future helpers.
#[allow(dead_code)]
fn _keep_imports(_: Option<softether::AccountSummary>) {}
