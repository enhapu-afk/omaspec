//! Editor messages, commands, input modes, and top-level keyboard shortcuts.

use std::path::PathBuf;
use std::sync::Arc;

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::pane_grid;
use iced::{Size, window};
use omaspec_core::Language;
use omaspec_core::skin::Pack;
use omaspec_model::Specs;
use omaspec_render::export::Format;

use super::compare::Target;
use super::prompt::ExportLook;
use super::{gallery, menu, picker, play, present, prompt, settings, table};
use crate::{paper, worker};

#[derive(Debug, Clone)]
pub enum Message {
    Editor(u64, scrive_iced::Event),
    Worker(worker::Event),
    Paper(u64, paper::Message),
    Resized(pane_grid::ResizeEvent),
    /// A click chose this area.
    Focus(pane_grid::Pane),
    ScaleFactor(window::Id, f32),
    Command(Command),
    /// A shortcut from this window. The picker opens there, so the keys
    /// that follow reach its field.
    Keyed(window::Id, Command),
    Select(usize),
    Close(usize),
    /// Jump to a zero-based line of the active document.
    JumpTo(usize),
    /// Open a file in a tab (or show the tab it is in).
    Open(PathBuf),
    /// Open or close one folder of the project tree. The path is relative
    /// to the project folder.
    ToggleDir(PathBuf),
    /// The diagrams found in a folder, for the file picker.
    Scanned(PathBuf, Vec<PathBuf>),
    /// The state machines and all diagrams found in a project folder.
    Specs(PathBuf, Arc<Specs>, Arc<omaspec_render::Atlas>),
    /// The same from a project's index, with the folders it looked into
    /// and its documents.
    Indexed(PathBuf, crate::index::Snapshot),
    /// A click on the trail over the diagram: back to that step.
    BackTo(usize),
    /// A click on a folder in the trail over a project's map: that
    /// folder's map, by its path in the project.
    MapFolder(String),
    PromptInput(String),
    PromptSubmit,
    /// A click on a look of the export prompt.
    PromptLook(ExportLook),
    /// The container the bottom line's animation folds.
    PromptFold(String),
    PickerInput(String),
    /// The clipboard's text, for *Paste* of the Edit menu.
    Pasted(Option<String>),
    /// The commits of the file in a tab with what each changed, for its
    /// history.
    Past(u64, Result<Vec<crate::history::Past>, String>),
    PickerSubmit,
    ReplaceInput(String),
    /// Replace every match in every tab.
    ReplaceSubmit,
    PickerClick(usize),
    /// A window got the focus back: files may have come or gone.
    Focused(window::Id),
    /// The window lost focus: disarms a pending Alt tap (e.g. Alt+Tab).
    Unfocused(window::Id),
    Copied(Result<&'static str, String>),
    Exported(Result<String, String>),
    /// What the desktop's dialog answered to where the export of this tab
    /// in this format goes.
    ExportAnswered(u64, Format, crate::file_dialog::Answer),
    /// What the desktop's folder dialog answered for the global export folder.
    ExportDirAnswered(crate::file_dialog::Answer),
    /// What the desktop's dialog answered to where the animation of this
    /// tab goes, and which container folds in it.
    AnimationAnswered(u64, crate::file_dialog::Answer),
    /// The desktop's dialog answered where to save a tab.
    SaveAsAnswered(u64, crate::file_dialog::Answer),
    /// The desktop's dialog answered which file (or, `true`, folder) to open.
    OpenAnswered(bool, crate::file_dialog::Answer),
    /// The desktop's dialog answered which trace to follow on this tab.
    FollowAnswered(u64, crate::file_dialog::Answer),
    /// The desktop's dialog answered the folder of a new project, of this
    /// language, with git or without.
    NewProjectAnswered(Language, bool, crate::file_dialog::Answer),
    /// What a project's export wrote, or why it wrote nothing.
    ProjectExported(Result<String, String>),
    /// Commits of the file in a tab, for the compare picker.
    Revisions(u64, Vec<(String, String)>),
    /// Revisions of the project at this folder a tab is in, for the compare
    /// picker.
    ProjectRevisions(u64, PathBuf, Vec<(String, String)>),
    /// What changed in the project at this folder since a revision (the
    /// revision and its label), or why that is not told.
    ProjectChanges(
        PathBuf,
        String,
        String,
        Result<Vec<omaspec_model::DiagramChanges>, String>,
    ),
    /// The recorded traces of a tab's state machine: label, file, object.
    Traces(u64, Vec<(String, PathBuf, String)>),
    /// The texts of the recorded traces of a tab's state machine, whose
    /// coverage is drawn over it.
    Covered(u64, Vec<String>),
    /// The text of a version to compare a tab with.
    Version(u64, Target, Result<String, String>),
    CloseRequested(window::Id),
    /// A frame while something moves; drawing again is all it does.
    Frame,
    /// The mouse came onto a tab (`true`) or left it.
    HoverTab(usize, bool),
    /// A vertical wheel over the tab bar. The bar scrolls sideways by this
    /// many pixels.
    ScrollTabs(f32),
    /// The window has this size now.
    WindowSized(window::Id, Size),
    /// The window moved to this outer logical position.
    WindowMoved(window::Id, iced::Point),
    /// Whether the window is currently maximized.
    WindowMaximized(window::Id, bool),
    /// The right mouse button at this point of the main window, over the
    /// editor: its context menu opens there (docs/adr/0025).
    ContextAt(table::Spot, iced::Point),
    /// A click on a root of the menu bar: its menu opens, or closes when
    /// it is the one open.
    OpenMenu(table::Menu),
    /// The mouse came onto a root while another menu of the bar is open:
    /// that one opens instead.
    HoverMenu(table::Menu),
    /// The mouse came onto this row of the open menu.
    MenuPoint(usize),
    /// The mouse came onto this entry of the child menu open.
    MenuPointChild(usize),
    /// A click on an entry of a menu.
    MenuRun(Command),
    /// A key went down or up in this window; a tap on Alt alone shows and
    /// hides the menu bar.
    Key(window::Id, iced::keyboard::Event),
    /// A mouse button went down in this window: disarms a pending Alt tap so
    /// Alt+click and Alt+drag never toggle the menu bar on release.
    PointerPressed(window::Id),
    GalleryInput(String),
    /// Show only this group of examples, or all.
    GalleryGroup(Option<crate::gallery::Group>),
    /// Show only the complex examples, or all again.
    GalleryComplex,
    /// Open this example (or the chosen one); and play it with `true`.
    GalleryOpen(Option<usize>, bool),
    /// The mouse came onto an example's tile (`true`) or left it.
    GalleryHover(usize, bool),
    /// An example's picture for its tile, drawn for the look named.
    Thumb(u64, usize, Result<gallery::Thumb, String>),
    /// Desktop light/dark preference changed when no Omarchy theme is active.
    SystemTheme(iced::theme::Mode),
    /// User chose a bundled theme (or `None` for Auto) in Settings.
    ChooseTheme(Option<String>),
    /// Absorbs clicks inside a modal card so the backdrop does not close it.
    Noop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Palette,
    /// An empty page takes the template of this language.
    StartFrom(Language),
    Save,
    SaveAs,
    Revert,
    Open,
    /// A folder for the sidebar.
    OpenFolder,
    /// Asks how, then where, and makes a project there.
    NewProject,
    Pick,
    FindAll,
    ReplaceAll,
    Compare,
    StopCompare,
    /// B as changed lines or as a diagram.
    CompareDiff,
    /// B as the changes in behavior or as a diagram.
    CompareBehavior,
    /// The tab written in the other language, in a new tab.
    Convert,
    /// Zoom and pan A and B together or apart.
    CompareSync,
    /// The way from B to A as a glide.
    CompareGlide,
    /// Between the search and the replacement.
    SwitchField,
    /// The export prompt's next look.
    NextLook,
    Format,
    /// A state machine or a scenario written evenly.
    Prettify,
    /// A Mermaid flowchart written the way mermaid.js reads it too.
    Portable,
    /// The list of what could be written at the caret.
    Suggest,
    /// The caret glides and the list arrives, or both stand at once.
    Motion,
    /// Wrap long lines in the text editor to fit the pane.
    WordWrap,
    /// The headings of a long diagram kept in sight at the pane's edge.
    KeepBands,
    /// JSON and YAML diagrams as a tree, or nested.
    JsonLayout,
    /// State machines shown as their tables of states and events, or as
    /// diagrams.
    StateTable,
    /// State machines shown as their life cycles on a ring, or as
    /// diagrams.
    StateOrbit,
    /// The outline beside the source, or not.
    Outline,
    /// The fix a finding on the caret's line carries.
    Fix,
    /// Every fix the findings carry.
    FixAll,
    /// Folds the block the caret is in.
    Collapse,
    /// Unfolds the block the caret is in.
    Expand,
    /// Folds every block.
    CollapseAll,
    /// Unfolds every block.
    ExpandAll,
    LanguageDetected,
    LanguagePlantUml,
    LanguageMermaid,
    CopyPng,
    CopySvg,
    ExportSvg,
    ExportPng,
    ExportJpeg,
    ExportPdf,
    ExportMarkdown,
    ExportZip,
    /// A page that plays the diagram (docs/adr/0031).
    ExportPresentation,
    /// A container folding and unfolding, as a picture that moves.
    ExportAnimation,
    /// Asks where, then writes the project as SVGs linked to one another
    /// and a ZIP of them.
    ExportProject,
    /// Sets a default folder that every diagram export starts in.
    SetExportDir,
    /// Clears the default export folder so exports default beside each file.
    ClearExportDir,
    /// Lints every diagram of the project and lists the findings.
    CheckProject,
    /// Lists where the name at the caret is used in the project.
    ShowUses,
    /// Lists the commits of the tab's file and what each changed.
    History,
    /// Lists the files opened last.
    OpenRecent,
    /// The search in the tab's own text.
    Find,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    CloseOthers,
    RenderNow,
    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,
    ToggleSidebar,
    /// Moves the focus to the area in that direction.
    Focus(pane_grid::Direction),
    /// The diagram in a window of its own, or back.
    Detach,
    /// Puts a skin pack into the source, or takes it out.
    Skin(Option<Pack>),
    /// Renames the diagram, state or event at the caret at every use in
    /// the project.
    RenameEverywhere,
    /// Lists the diagram's labels; the one chosen lights up.
    FindInDiagram,
    /// Takes the bends of the line at the caret out of the source.
    ResetLine,
    /// Takes every line by hand out of the source.
    ResetLines,
    /// Focuses the diagram on the box at the caret, or ends the focus.
    FocusBox,
    /// Folds the container at the caret to its box, or unfolds it.
    FoldBox,
    /// A color for the box at the caret, kept in the source.
    ColorBox,
    /// The label of the line at the caret to the other side of its line.
    LabelSide,
    /// Unfolds every container of the diagram.
    UnfoldAll,
    /// Colors the diagram with the active Omarchy theme, without writing
    /// that into the file. Again uses the colors the file already has.
    FollowTheme,
    /// Opens the gallery of examples, or closes it.
    Gallery,
    /// Opens the example chosen in the gallery; and plays it with `true`.
    OpenExample(bool),
    /// Puts the chosen example in at the caret (Ctrl+Enter in the gallery).
    InsertExample,
    /// The gallery's next group of examples.
    NextGroup,
    PreviousGroup,
    /// Opens the Help Omaspec folder and its menu diagram.
    OpenHelp,
    /// Copies the Omaspec version string to the clipboard.
    CopyVersion,
    /// Back to the folder before Help Omaspec.
    LeaveHelp,
    /// Back out of a diagram a link was followed into.
    Back,
    Quit,
    Cancel,
    Up,
    Down,
    Left,
    Right,
    ZoomIn,
    ZoomOut,
    ActualSize,
    Fit,
    /// Plays the diagram's state machine or scenario, or stops it.
    Play,
    /// Presents the diagram: full screen in its own window, played, the
    /// speaker's notes in this one; or ends the presentation.
    Present,
    /// While presenting: the diagram's window full screen, or not.
    PresentFullScreen,
    /// Plays a recorded trace of the state machine on screen.
    PlayTrace,
    /// Follows a trace as it is written, on the state machine on screen
    /// (docs/adr/0036).
    FollowTrace,
    /// Draws what the recorded traces of the project take of the state
    /// machine on screen, or stops drawing it.
    Coverage,
    /// A step of the play.
    PlayAsk(paper::Ask),
    StopPlay,
    /// Enter in a menu: the entry the highlight is on.
    Choose,
    /// The menu bar shows or hides; the session keeps it.
    ToggleMenuBar,
    /// The toolbar over the diagram shows or hides; the session keeps it.
    ToggleToolbar,
    /// Opens or closes the settings dialog (`Ctrl+,`).
    Settings,
    /// This menu of the bar opens (F10: File).
    OpenMenu(table::Menu),
}

/// What the keyboard is busy with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Editing,
    Prompt,
    Picker,
    /// The gallery of examples: the arrows move between its tiles.
    Gallery,
    /// The settings card over the main window.
    Settings,
    /// A play runs in the focused diagram: digits take its options.
    Playing,
    /// A diagram is presented: the keys of a presentation, in both
    /// windows ([`present::key`]).
    Presenting,
    /// A menu is open: the arrows move in it, Enter chooses, any other
    /// key closes it.
    Menu,
}

/// The window's keys: those of what the keyboard is busy with first,
/// each beside its mode ([`gallery::key`], [`play::key`],
/// [`prompt::key`], [`picker::key`], [`menu::key`]), then the
/// window's own, which reach every mode but an open menu.
pub(super) fn shortcut(key: &Key, mods: Modifiers, mode: Mode) -> Option<Command> {
    let own = match mode {
        // An open menu takes every key.
        Mode::Menu => return menu::key(key),
        Mode::Gallery => gallery::key(key, mods),
        Mode::Settings => settings::key(key, mods),
        Mode::Playing => play::key(key, mods),
        Mode::Presenting => present::key(key, mods),
        Mode::Prompt => prompt::key(key, mods),
        Mode::Picker => picker::key(key, mods),
        Mode::Editing => editing_key(key, mods),
    };
    own.or_else(|| window_key(key, mods, mode))
        .filter(|command| !(mode == Mode::Prompt && blocks_while_asking(*command)))
}

/// The keys of the window at rest: the name at the caret, the menu bar,
/// the way back out of a link, and the areas.
pub(super) fn editing_key(key: &Key, mods: Modifiers) -> Option<Command> {
    let plain = !mods.control() && !mods.alt() && !mods.logo();
    let alt = mods.alt() && !mods.control();
    let ctrl_alt = mods.control() && mods.alt() && !mods.shift();
    let Key::Named(named) = key.as_ref() else {
        return None;
    };
    Some(match named {
        Named::F2 if plain => Command::RenameEverywhere,
        Named::F10 if plain => Command::OpenMenu(table::Menu::File),
        Named::ArrowLeft if alt && !mods.shift() => Command::Back,
        Named::ArrowLeft if ctrl_alt => Command::Focus(pane_grid::Direction::Left),
        Named::ArrowRight if ctrl_alt => Command::Focus(pane_grid::Direction::Right),
        Named::ArrowUp if ctrl_alt => Command::Focus(pane_grid::Direction::Up),
        Named::ArrowDown if ctrl_alt => Command::Focus(pane_grid::Direction::Down),
        _ => return None,
    })
}

/// The keys every mode shares: F5 plays unless a field has the keys,
/// Escape leaves the mode, and the commands with Ctrl and Alt.
pub(super) fn window_key(key: &Key, mods: Modifiers, mode: Mode) -> Option<Command> {
    let ctrl = mods.control() && !mods.alt();
    let alt = mods.alt() && !mods.control();
    match key.as_ref() {
        Key::Named(Named::F5) if mods.shift() && !matches!(mode, Mode::Prompt | Mode::Picker) => {
            Some(Command::Present)
        }
        Key::Named(Named::F5) if !matches!(mode, Mode::Prompt | Mode::Picker) => {
            Some(Command::Play)
        }
        Key::Named(Named::Escape) if mode != Mode::Editing => Some(Command::Cancel),
        Key::Named(Named::Enter) if ctrl => Some(Command::RenderNow),
        Key::Named(Named::Space) if ctrl && mode == Mode::Editing => Some(Command::Suggest),
        Key::Named(Named::PageDown) if ctrl => Some(Command::NextTab),
        Key::Named(Named::PageUp) if ctrl => Some(Command::PreviousTab),
        Key::Named(Named::Tab) if ctrl && mods.shift() => Some(Command::PreviousTab),
        Key::Named(Named::Tab) if ctrl => Some(Command::NextTab),
        Key::Character(c) if ctrl => match c.to_ascii_lowercase().as_str() {
            "s" if mods.shift() => Some(Command::SaveAs),
            "p" if mods.shift() => Some(Command::Palette),
            "f" if mods.shift() => Some(Command::FindAll),
            "f" => Some(Command::Find),
            "h" if mods.shift() => Some(Command::ReplaceAll),
            "d" if mods.shift() => Some(Command::Compare),
            "e" if mods.shift() => Some(Command::Gallery),
            "i" if mods.shift() => Some(Command::Format),
            "." => Some(Command::Fix),
            "," if !mods.shift() => Some(Command::Settings),
            "c" if mods.shift() => Some(Command::CopyPng),
            "s" => Some(Command::Save),
            "o" if mods.shift() => Some(Command::OpenFolder),
            "o" => Some(Command::Open),
            "p" => Some(Command::Pick),
            "n" if mods.shift() => Some(Command::Detach),
            "n" => Some(Command::NewTab),
            "w" => Some(Command::CloseTab),
            "b" => Some(Command::ToggleSidebar),
            "q" => Some(Command::Quit),
            "[" if mods.shift() => Some(Command::Collapse),
            "]" if mods.shift() => Some(Command::Expand),
            _ => None,
        },
        Key::Character(c) if alt => match c.to_ascii_lowercase().as_str() {
            "=" | "+" => Some(Command::ZoomIn),
            "-" => Some(Command::ZoomOut),
            "0" => Some(Command::ActualSize),
            "f" => Some(Command::Fit),
            "z" if !mods.shift() => Some(Command::WordWrap),
            _ => None,
        },
        _ => None,
    }
}

/// Close, save, tab and quit keys stay out of the prompt, so Enter still
/// answers the question that is open.
pub(super) fn blocks_while_asking(command: Command) -> bool {
    matches!(
        command,
        Command::CloseTab
            | Command::CloseOthers
            | Command::NextTab
            | Command::PreviousTab
            | Command::NewTab
            | Command::Save
            | Command::SaveAs
            | Command::Open
            | Command::OpenFolder
            | Command::NewProject
            | Command::Quit
    )
}
