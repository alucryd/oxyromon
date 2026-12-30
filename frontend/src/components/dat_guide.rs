//! What a newcomer needs before a first import: which DAT to get, and files to
//! practise with.

use leptos::prelude::*;

/// Which DAT fits which games, folded until asked for.
#[component]
pub fn DatGuide() -> impl IntoView {
    view! {
        <details class="guide">
            <summary>"Which DAT do I need?"</summary>
            <p>"One per system, for the kind of dump you have:"</p>
            <ul>
                <li>
                    <strong>"Cartridges"</strong>
                    ", such as the Game Boy, SNES or Mega Drive, and older computers: "
                    <a href="https://datomatic.no-intro.org/" target="_blank" rel="noopener">
                        "No-Intro, on Dat-o-Matic"
                    </a>
                    "."
                </li>
                <li>
                    <strong>"Discs"</strong>
                    ", such as the PlayStation, Saturn or GameCube: "
                    <a href="https://redump.info/" target="_blank" rel="noopener">"Redump"</a>
                    ", which oxyROMon can also download for you."
                </li>
                <li>
                    <strong>"Arcade"</strong>
                    ": the DAT of your emulator's own version, from "
                    <a href="https://www.progettosnaps.net/index.php" target="_blank" rel="noopener">
                        "Progetto-Snaps"
                    </a>
                    " for MAME or "
                    <a
                        href="https://git.libretro.com/libretro/FBNeo/-/tree/master/dats"
                        target="_blank"
                        rel="noopener"
                    >
                        "libretro"
                    </a>
                    " for FBNeo."
                </li>
            </ul>
        </details>
    }
}

/// A tiny DAT and two files served by oxyROMon itself, to try an import with.
/// The user downloads then imports them: nothing enters the library otherwise.
#[component]
pub fn Practice() -> impl IntoView {
    view! {
        <details class="guide">
            <summary>"Try it with practice files"</summary>
            <p>
                "These games are fictional and there is nothing to play. Importing the DAT adds a system called Practice - Fictional Handheld to your library. Delete it from its menu when you are done."
            </p>
            <ol>
                <li>
                    "Download "
                    <a href="/practice/practice.dat" download="practice.dat">"practice.dat"</a>
                    ", "
                    <a href="/practice/dump_01.rom" download="dump_01.rom">"dump_01.rom"</a>
                    " and "
                    <a href="/practice/unknown.rom" download="unknown.rom">"unknown.rom"</a>
                    "."
                </li>
                <li>"Import the DAT here, then both ROMs with Add your first ROM."</li>
                <li>
                    "dump_01.rom becomes Signal Lake (USA): its contents are in the DAT, whatever it is called. unknown.rom is in no DAT, so it is not added."
                </li>
            </ol>
        </details>
    }
}
