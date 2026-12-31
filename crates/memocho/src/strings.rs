//! User-facing text, in Spanish and English.

use std::sync::LazyLock;

pub struct Strings {
    pub language: &'static str,
    pub untitled: &'static str,
    pub menu: &'static str,
    pub file: &'static str,
    pub edit: &'static str,
    pub view: &'static str,
    pub new_tab: &'static str,
    pub open: &'static str,
    pub save: &'static str,
    pub save_as: &'static str,
    pub save_all: &'static str,
    pub close_tab: &'static str,
    pub quit: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub cut: &'static str,
    pub copy: &'static str,
    pub paste: &'static str,
    pub select_all: &'static str,
    pub word_wrap: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub zoom_reset: &'static str,
    pub cancel: &'static str,
    pub accept: &'static str,
    pub dont_save: &'static str,
    pub discard: &'static str,
    pub open_anyway: &'static str,
    pub ask_save: &'static str,
    pub ask_save_detail: &'static str,
    pub ask_save_many: &'static str,
    pub cannot_open: &'static str,
    pub cannot_save: &'static str,
    pub already_open: &'static str,
    pub already_open_elsewhere: &'static str,
    pub not_a_file: &'static str,
    pub not_utf8: &'static str,
    pub slow_lines: &'static str,
    pub slow_lines_detail: &'static str,
    pub freezing_lines: &'static str,
    pub recovery: &'static str,
    pub not_found: &'static str,
    pub no_permission: &'static str,
    pub disk_full: &'static str,
    pub read_only_disk: &'static str,
}

const ES: Strings = Strings {
    language: "es",
    untitled: "Sin título.txt",
    menu: "Menú",
    file: "Archivo",
    edit: "Edición",
    view: "Ver",
    new_tab: "Nueva pestaña",
    open: "Abrir…",
    save: "Guardar",
    save_as: "Guardar como…",
    save_all: "Guardar todo",
    close_tab: "Cerrar pestaña",
    quit: "Salir de Memocho",
    undo: "Deshacer",
    redo: "Rehacer",
    cut: "Cortar",
    copy: "Copiar",
    paste: "Pegar",
    select_all: "Seleccionar todo",
    word_wrap: "Ajuste de línea",
    zoom_in: "Acercar",
    zoom_out: "Alejar",
    zoom_reset: "Tamaño normal",
    cancel: "Cancelar",
    accept: "Aceptar",
    dont_save: "No guardar",
    discard: "Descartar cambios",
    open_anyway: "Abrir de todos modos",
    ask_save: "¿Guardar los cambios de «{}»?",
    ask_save_detail: "Si no los guardas, se perderán.",
    ask_save_many: "Hay cambios sin guardar en {} documentos",
    cannot_open: "No se pudo abrir «{}»",
    cannot_save: "No se pudo guardar «{}»",
    already_open: "«{}» ya estaba abierto",
    already_open_elsewhere: "Ese archivo está abierto en otra pestaña. Ciérrala o elige otro nombre.",
    not_a_file: "No es un archivo de texto.",
    not_utf8: "No está en UTF-8. Memocho todavía no abre otras codificaciones; no se modificó el archivo.",
    slow_lines: "«{}» tiene líneas muy largas",
    slow_lines_detail: "Memocho puede responder lento al escribir en este archivo.",
    freezing_lines: "Tiene líneas de más de un millón de caracteres, que congelarían Memocho.",
    recovery: "El archivo pudo quedar incompleto. Hay una copia completa en:",
    not_found: "La carpeta o el archivo no existe.",
    no_permission: "No tienes permiso.",
    disk_full: "El disco está lleno.",
    read_only_disk: "El disco es de solo lectura.",
};

const EN: Strings = Strings {
    language: "en",
    untitled: "Untitled.txt",
    menu: "Menu",
    file: "File",
    edit: "Edit",
    view: "View",
    new_tab: "New Tab",
    open: "Open…",
    save: "Save",
    save_as: "Save As…",
    save_all: "Save All",
    close_tab: "Close Tab",
    quit: "Quit Memocho",
    undo: "Undo",
    redo: "Redo",
    cut: "Cut",
    copy: "Copy",
    paste: "Paste",
    select_all: "Select All",
    word_wrap: "Word Wrap",
    zoom_in: "Zoom In",
    zoom_out: "Zoom Out",
    zoom_reset: "Actual Size",
    cancel: "Cancel",
    accept: "OK",
    dont_save: "Don’t Save",
    discard: "Discard Changes",
    open_anyway: "Open Anyway",
    ask_save: "Save changes to “{}”?",
    ask_save_detail: "They will be lost if you don’t save them.",
    ask_save_many: "{} documents have unsaved changes",
    cannot_open: "Could not open “{}”",
    cannot_save: "Could not save “{}”",
    already_open: "“{}” was already open",
    already_open_elsewhere: "That file is open in another tab. Close it or pick another name.",
    not_a_file: "It is not a text file.",
    not_utf8: "It is not UTF-8. Memocho cannot open other encodings yet; the file was not changed.",
    slow_lines: "“{}” has very long lines",
    slow_lines_detail: "Memocho may respond slowly while you type in this file.",
    freezing_lines: "It has lines of over a million characters, which would freeze Memocho.",
    recovery: "The file may be incomplete. There is a full copy at:",
    not_found: "The folder or file does not exist.",
    no_permission: "You don’t have permission.",
    disk_full: "The disk is full.",
    read_only_disk: "The disk is read-only.",
};

/// The language of the usual POSIX locale variables or, without them as when
/// Finder opens the app, the system's. English when it is neither of ours.
pub fn strings() -> &'static Strings {
    static CURRENT: LazyLock<&Strings> = LazyLock::new(|| {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .or_else(sys_locale::get_locale)
            .unwrap_or_default();
        for_locale(&locale)
    });
    *CURRENT
}

fn for_locale(locale: &str) -> &'static Strings {
    if locale.starts_with("es") { &ES } else { &EN }
}

/// Puts `value` where `template` has `{}`.
pub fn fill_in(template: &str, value: impl std::fmt::Display) -> String {
    template.replacen("{}", &value.to_string(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_language_from_locale() {
        assert_eq!(for_locale("es_MX.UTF-8").language, "es");
        assert_eq!(for_locale("en_US.UTF-8").language, "en");
        assert_eq!(for_locale("").language, "en");
    }

    #[test]
    fn fills_in_even_when_the_value_has_braces() {
        assert_eq!(fill_in("a {} b", "{}.txt"), "a {}.txt b");
    }
}
