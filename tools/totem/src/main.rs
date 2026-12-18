//! `totem`: command-line tools for the Totem split keyboard.

mod firmware;
mod flash;
mod halves;
mod keys;
mod minecraft;
mod repo;
mod show;
mod status;
mod studio_cmd;
mod studio_diff;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use halves::Side;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "totem",
    version,
    about = "Tools for the Totem split keyboard (ZMK): draw the keymap, check status, fetch and flash firmware, compare with the live keyboard",
    long_about = None,
    after_help = "Run from inside the totem-paul repo, or pass --repo. Exit codes: 0 ok, 1 problem found, 2 keyboard unreachable or locked."
)]
struct Cli {
    /// Path to the totem-paul repo (default: search upwards from the current directory for config/totem.keymap)
    #[arg(long, global = true, value_name = "PATH")]
    repo: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the keymap
    Keymap {
        #[command(subcommand)]
        cmd: KeymapCmd,
    },
    /// One-screen status: USB, bootloader, Studio port, battery, latest firmware build
    Status {
        /// Print JSON instead of text
        #[arg(long)]
        json: bool,
        /// Skip the Bluetooth battery read (takes up to 10 s)
        #[arg(long)]
        no_ble: bool,
        /// Skip the GitHub build lookup
        #[arg(long)]
        no_network: bool,
    },
    /// Download firmware built by GitHub Actions
    Firmware {
        #[command(subcommand)]
        cmd: FirmwareCmd,
    },
    /// Remember which USB serial belongs to the left/right half (stored in ~/.config/totem, never printed)
    Halves {
        #[command(subcommand)]
        cmd: Option<HalvesCmd>,
    },
    /// Flash firmware to one half (double-press its reset button when asked)
    Flash(FlashArgs),
    /// Check things against the keymap
    Check {
        #[command(subcommand)]
        cmd: CheckCmd,
    },
    /// Compare config/totem.keymap with the live keymap on the keyboard (via ZMK Studio)
    Diff,
    /// Write changes made in ZMK Studio back into config/totem.keymap
    Pull {
        /// Only show what would change (same as `totem diff`)
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum KeymapCmd {
    /// Draw layers in the terminal with tap and hold labels
    Show {
        /// Show only this layer (name or node, e.g. NAV)
        #[arg(long)]
        layer: Option<String>,
        /// Print the parsed keymap as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum FirmwareCmd {
    /// Download the latest successful build into firmware/<branch>-<sha>/
    Fetch {
        /// Download this workflow run instead of the latest successful one
        #[arg(long, value_name = "ID")]
        run: Option<u64>,
        /// Branch to take the latest build from
        #[arg(long, default_value = "main")]
        branch: String,
    },
}

#[derive(Subcommand)]
enum HalvesCmd {
    /// Register the half currently on USB (plug in only that half)
    Register {
        #[arg(value_enum)]
        side: SideArg,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SideArg {
    Left,
    Right,
}

impl From<SideArg> for Side {
    fn from(s: SideArg) -> Side {
        match s {
            SideArg::Left => Side::Left,
            SideArg::Right => Side::Right,
        }
    }
}

#[derive(Args)]
struct FlashArgs {
    #[arg(value_enum)]
    side: SideArg,
    /// Firmware file (default: newest firmware/*/totem_<side>-*.uf2)
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
    /// Skip the checks that the right half is in bootloader mode
    #[arg(long)]
    force: bool,
    /// Seconds to wait for the bootloader drive
    #[arg(long, default_value_t = 120, value_name = "SECS")]
    timeout: u64,
}

#[derive(Subcommand)]
enum CheckCmd {
    /// Check whether Minecraft's key binds are reachable on the keyboard
    Minecraft {
        /// options.txt to read (default: ~/Library/Application Support/minecraft/options.txt)
        #[arg(long, value_name = "PATH", conflicts_with_all = ["instance", "list"])]
        options: Option<PathBuf>,
        /// CurseForge instance name (reads its options.txt)
        #[arg(long, value_name = "NAME", conflicts_with = "list")]
        instance: Option<String>,
        /// List the options.txt files found and exit
        #[arg(long)]
        list: bool,
        /// Layer to check (default: GAME if the keymap has one, else BASE)
        #[arg(long)]
        layer: Option<String>,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
}

fn run(cli: Cli) -> Result<i32> {
    let repo = || repo::resolve_repo(cli.repo.as_deref());
    match cli.command {
        Cmd::Keymap {
            cmd: KeymapCmd::Show { layer, json },
        } => {
            let repo = repo()?;
            let km = repo::load_keymap(&repo)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&km)?);
                return Ok(0);
            }
            let only = match &layer {
                Some(n) => Some(
                    km.layer_index(n)
                        .ok_or_else(|| anyhow::anyhow!("no layer named {n:?}"))?,
                ),
                None => None,
            };
            let cells = repo::load_layout(&repo)?.text_cells();
            print!("{}", show::render(&km, &cells, only));
            Ok(0)
        }
        Cmd::Status {
            json,
            no_ble,
            no_network,
        } => status::run(
            &repo()?,
            &status::Args {
                json,
                no_ble,
                no_network,
            },
        ),
        Cmd::Firmware {
            cmd: FirmwareCmd::Fetch { run, branch },
        } => {
            firmware::fetch(&repo()?, run, &branch)?;
            Ok(0)
        }
        Cmd::Halves { cmd: None } => {
            halves::list()?;
            Ok(0)
        }
        Cmd::Halves {
            cmd: Some(HalvesCmd::Register { side }),
        } => {
            halves::register(side.into())?;
            Ok(0)
        }
        Cmd::Flash(a) => flash::run(
            &repo()?,
            &flash::Args {
                side: a.side.into(),
                file: a.file,
                force: a.force,
                timeout: a.timeout,
            },
        ),
        Cmd::Check {
            cmd:
                CheckCmd::Minecraft {
                    options,
                    instance,
                    list,
                    layer,
                    json,
                },
        } => {
            let repo = if list { PathBuf::new() } else { repo()? };
            minecraft::run(
                &repo,
                &minecraft::Args {
                    options,
                    instance,
                    list,
                    layer,
                    json,
                },
            )
        }
        Cmd::Diff => studio_cmd::diff(&repo()?),
        Cmd::Pull { dry_run } => studio_cmd::pull(&repo()?, dry_run),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_examples() {
        let c = Cli::try_parse_from(["totem", "keymap", "show", "--layer", "NAV"]).unwrap();
        assert!(matches!(c.command, Cmd::Keymap { .. }));
        assert!(Cli::try_parse_from(["totem", "flash", "left", "--force"]).is_ok());
        assert!(Cli::try_parse_from(["totem", "flash", "middle"]).is_err());
        assert!(Cli::try_parse_from(["totem", "check", "minecraft", "--list"]).is_ok());
        assert!(Cli::try_parse_from(["totem", "pull", "--dry-run"]).is_ok());
        assert!(Cli::try_parse_from(["totem", "halves"]).is_ok());
        assert!(Cli::try_parse_from(["totem", "halves", "register", "right"]).is_ok());
    }
}
