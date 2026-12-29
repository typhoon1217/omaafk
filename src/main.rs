//! omaafk — Omarchy 를 위한 AFK 장면 (비공식 커뮤니티 도구)
//!
//! 자리를 비운 동안 화면에 벽난로·어항·강아지 같은 장면을 띄우고,
//! herdr 에이전트 작업 상태를 함께 보여 준다.

mod args;
mod ascii;
mod canvas;
mod config;
mod fetch;
mod hypr;
mod install;
mod noise;
mod owl;
mod scene;
mod screensaver;
mod status;
mod term;
mod theme;
mod video;
mod widget;
mod wl;

use args::Args;

const HELP: &str = "\
omaafk — ambient AFK scenes for Omarchy, with herdr agent status (unofficial)

USAGE
  omaafk [ascii] [OPTIONS]        terminal scene (quit with q / Esc / Ctrl-C)
  omaafk gpu [OPTIONS]            GPU shader scene + widgets on every monitor
  omaafk video [--file PATH]      fullscreen looping video + widgets
  omaafk fetch                    download the Blender fireplace video
  omaafk screensaver [force]      run the screensaver as configured
  omaafk install | uninstall      hook into / unhook from Omarchy's screensaver
  omaafk config                   show the config file and current values
  omaafk widgets [init]           list widgets / write the default widget files
  omaafk widgets store [QUERY]    browse the omarchy-widgets (OWL) store
  omaafk widgets add AUTHOR/NAME  install a store widget and show it
  omaafk widgets preview F.owl    paint an OWL widget to a PNG

OPTIONS
  --scene NAME      ascii: fire, aquarium, pet   gpu: fire, aurora, aquarium, valley
  --season NAME     gpu aquarium: auto, winter, spring, summer, autumn
  --screensaver     exit on any key or mouse movement
  --no-status       hide herdr agent status
  --no-widgets      gpu/video: no widgets
  --file PATH       video: file to play
  --demo            fake herdr status (screenshots, testing)
  --fps N           frames per second (ascii 18, gpu 30)
  --scale N         gpu: render at 1/N resolution (default 4)
  --seconds N       exit after N seconds
  -V, --version     print the version
";

fn main() {
    let args = Args::from_env();
    let result = match args.command.as_deref() {
        None | Some("ascii") => ascii::run(&args),
        Some("gpu") => wl::run(&args, wl::Mode::Gpu),
        Some("video") => video::run(&args),
        Some("fetch") => fetch::run(),
        Some("screensaver") => screensaver::run(&args),
        Some("install") => install::install(),
        Some("uninstall") => install::uninstall(),
        Some("config") => config::show(),
        Some("widgets") => widget::cli(&args),
        Some("help") | Some("-h") | Some("--help") => {
            print!("{HELP}");
            Ok(())
        }
        Some("-V") | Some("--version") => {
            println!("omaafk {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => {
            eprintln!("omaafk: unknown command '{other}'\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("omaafk: {e}");
        std::process::exit(1);
    }
}
