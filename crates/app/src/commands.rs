use craft::ui::contract::CommandSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, CommandSet)]
#[command(prefix = "translationcraft")]
#[non_exhaustive]
pub enum AppCommand {
    #[command(label = "Open Folder…", default = "Cmd+O")]
    OpenFolder,
    #[command(label = "Save", default = "Cmd+S")]
    Save,
    #[command(label = "Add Key", default = "Cmd+N")]
    AddKey,
    #[command(label = "Undo", default = "Cmd+Z")]
    Undo,
    #[command(label = "Redo", default = "Cmd+Shift+Z")]
    Redo,
    #[command(label = "AI Translation…")]
    AiSettings,
    #[command(label = "Translate Missing")]
    TranslateMissing,
    #[command(label = "Read as ICU MessageFormat")]
    IcuFormat,
}
