use std::env;
use std::io::{self, Write};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};

#[cfg(target_os = "windows")]
const LOGO: &[&str] = &[
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "                              ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
    "  ████████████  ████████████  ",
];

#[cfg(target_os = "macos")]
const LOGO: &[&str] = &[
    r"                    'c.       ",
    r"                 ,xNMM.       ",
    r"               .OMMMMo        ",
    r"               OMMM0,         ",
    r"     .;loddo:' loolloddol;.   ",
    r"   cKMMMMMMMMMMNWMMMMMMMMMM0: ",
    r" .KMMMMMMMMMMMMMMMMMMMMMMMWd. ",
    r" XMMMMMMMMMMMMMMMMMMMMMMMX.   ",
    r";MMMMMMMMMMMMMMMMMMMMMMMM:    ",
    r":MMMMMMMMMMMMMMMMMMMMMMMM:    ",
    r".MMMMMMMMMMMMMMMMMMMMMMMMX.   ",
    r" kMMMMMMMMMMMMMMMMMMMMMMMMWd. ",
];

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const LOGO: &[&str] = &[
    r"          .---.               ",
    r"         /     \              ",
    r"         \.@-@./              ",
    r"         /`\_/`\              ",
    r"        //  _  \\             ",
    r"       | \     )|_            ",
    r"      /`\_`>  <_/ \           ",
    r"      \__/'---'\__/           ",
];

pub fn run_pulsefetch(out: &mut dyn Write) -> io::Result<()> {
    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything()),
    );
    sys.refresh_cpu_list(CpuRefreshKind::everything());
    sys.refresh_memory();

    let user = env::var("USERNAME")
        .or_else(|_| env::var("USER"))
        .unwrap_or_else(|_| String::from("slayer"));
    let host = System::host_name().unwrap_or_else(|| String::from("pulse-pc"));
    let os = System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_string());
    let kernel = System::kernel_version().unwrap_or_else(|| String::from("unknown"));
    let arch = std::env::consts::ARCH;

    let uptime_secs = System::uptime();
    let hours = uptime_secs / 3600;
    let mins = (uptime_secs % 3600) / 60;
    let uptime = format!("{}h {}m", hours, mins);

    let cpu_name = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_else(|| String::from("Unknown CPU"));
    let cpu_cores = sys.cpus().len();

    let used_mem_gb = sys.used_memory() as f64 / 1024.0 / 1024.0 / 1024.0;
    let total_mem_gb = sys.total_memory() as f64 / 1024.0 / 1024.0 / 1024.0;

    let header = format!("\x1b[36m{}\x1b[0m@\x1b[35m{}\x1b[0m", user, host);
    let sep = "-".repeat(user.len() + 1 + host.len());

    let palette = concat!(
        "\x1b[40m   \x1b[41m   \x1b[42m   \x1b[43m   ",
        "\x1b[44m   \x1b[45m   \x1b[46m   \x1b[47m   \x1b[0m"
    );

    let info: Vec<String> = vec![
        header,
        format!("\x1b[90m{}\x1b[0m", sep),
        format!("\x1b[36mOS:\x1b[0m      {} ({})", os, arch),
        format!("\x1b[36mKernel:\x1b[0m  {}", kernel),
        format!("\x1b[36mUptime:\x1b[0m  {}", uptime),
        format!("\x1b[36mShell:\x1b[0m   psh (Pulse Shell) v{}", env!("CARGO_PKG_VERSION")),
        format!("\x1b[36mCPU:\x1b[0m     {} ({} threads)", cpu_name, cpu_cores),
        format!("\x1b[36mMemory:\x1b[0m  {:.2} GiB / {:.2} GiB", used_mem_gb, total_mem_gb),
        String::new(),
        palette.to_string(),
    ];

    let logo_color = if cfg!(target_os = "windows") {
        "\x1b[36m"
    } else if cfg!(target_os = "macos") {
        "\x1b[37m"
    } else {
        "\x1b[33m"
    };

    writeln!(out)?;
    let rows = LOGO.len().max(info.len());
    let blank_left = " ".repeat(30);
    for i in 0..rows {
        let left = LOGO.get(i).copied().unwrap_or(&blank_left);
        let right = info.get(i).map(|s| s.as_str()).unwrap_or("");
        writeln!(out, "{}{}\x1b[0m  {}", logo_color, left, right)?;
    }
    writeln!(out)?;
    Ok(())
}
