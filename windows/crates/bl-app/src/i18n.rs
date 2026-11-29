//! The original app's gettext catalogues (`po/*.po`), embedded at build time
//! and picked by the Windows display language. Strings not in the original
//! catalogues (Windows-only text) carry their own translations in
//! [`WINDOWS_TEXT`].

use std::collections::HashMap;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

static CATALOG: OnceLock<(String, HashMap<String, String>)> = OnceLock::new();

/// The catalogue code chosen for `locale` ("pt-BR" → "pt_BR", "es-ES" → "es").
fn pick(locale: &str) -> Option<&'static str> {
    let norm = locale.replace('-', "_");
    let lang = norm.split('_').next().unwrap_or("");
    LOCALES
        .iter()
        .map(|(c, _)| *c)
        .find(|c| c.eq_ignore_ascii_case(&norm))
        .or_else(|| LOCALES.iter().map(|(c, _)| *c).find(|c| c.eq_ignore_ascii_case(lang)))
}

pub fn init() {
    let locale = std::env::var("BL_LANG")
        .ok()
        .or_else(sys_locale::get_locale)
        .unwrap_or_else(|| "en".into());
    let code = pick(&locale).unwrap_or("en");
    let po = LOCALES.iter().find(|(c, _)| *c == code).map_or("", |(_, p)| *p);
    let _ = CATALOG.set((code.to_string(), parse_po(po)));
}

/// `_()` of the original app.
pub fn tr(msgid: &str) -> String {
    if let Some((code, map)) = CATALOG.get() {
        if let Some(s) = map.get(msgid).filter(|s| !s.is_empty()) {
            return s.clone();
        }
        let lang = code.split('_').next().unwrap_or("");
        if let Some((_, t)) = WINDOWS_TEXT
            .iter()
            .find(|(id, _)| *id == msgid)
            .and_then(|(_, ts)| ts.iter().find(|(l, _)| *l == lang))
        {
            return (*t).to_string();
        }
    }
    msgid.to_string()
}

/// Text the Windows port adds (devices, virtual cable). English is the msgid.
static WINDOWS_TEXT: &[(&str, &[(&str, &str)])] = &[
    ("Devices", &[("pt", "Dispositivos"), ("es", "Dispositivos")]),
    ("Real microphone", &[("pt", "Microfone real"), ("es", "Micrófono real")]),
    (
        "Filtered microphone goes to",
        &[("pt", "O microfone filtrado vai para"), ("es", "El micrófono filtrado va a")],
    ),
    (
        "Pick the virtual cable's input (for example “CABLE Input”). Then, in Discord, Meet or OBS, choose “CABLE Output” as the microphone.",
        &[
            (
                "pt",
                "Escolha a entrada do cabo virtual (por exemplo “CABLE Input”). Depois, no Discord, Meet ou OBS, escolha “CABLE Output” como microfone.",
            ),
            (
                "es",
                "Elija la entrada del cable virtual (por ejemplo “CABLE Input”). Luego, en Discord, Meet u OBS, elija “CABLE Output” como micrófono.",
            ),
        ],
    ),
    ("Speakers (echo reference)", &[("pt", "Alto-falantes (referência do eco)"), ("es", "Altavoces (referencia del eco)")]),
    ("System default", &[("pt", "Padrão do sistema"), ("es", "Predeterminado del sistema")]),
    (
        "No virtual cable found. Install VB-CABLE (free) and open this app again.",
        &[
            ("pt", "Nenhum cabo virtual encontrado. Instale o VB-CABLE (gratuito) e abra o app de novo."),
            ("es", "No se encontró un cable virtual. Instale VB-CABLE (gratis) y abra la aplicación de nuevo."),
        ],
    ),
    ("Download VB-CABLE", &[("pt", "Baixar o VB-CABLE"), ("es", "Descargar VB-CABLE")]),
    ("Model", &[("pt", "Modelo"), ("es", "Modelo")]),
    ("Low latency", &[("pt", "Baixa latência"), ("es", "Baja latencia")]),
    ("Advanced", &[("pt", "Avançado"), ("es", "Avanzado")]),
    ("Remove low rumble", &[("pt", "Remover ronco grave"), ("es", "Quitar zumbido grave")]),
    ("Noise gate", &[("pt", "Gate de ruído"), ("es", "Puerta de ruido")]),
    ("Compressor", &[("pt", "Compressor"), ("es", "Compresor")]),
    ("Change voice", &[("pt", "Mudar a voz"), ("es", "Cambiar la voz")]),
    ("Deeper", &[("pt", "Mais grave"), ("es", "Más grave")]),
    ("Higher", &[("pt", "Mais aguda"), ("es", "Más aguda")]),
    ("Voice gate depth", &[("pt", "Profundidade do portão de voz"), ("es", "Profundidad de la puerta de voz")]),
    ("Detector", &[("pt", "Detector"), ("es", "Detector")]),
    ("Quiet pauses", &[("pt", "Pausas silenciosas"), ("es", "Pausas silenciosas")]),
    ("Post filter", &[("pt", "Pós-filtro"), ("es", "Posfiltro")]),
    ("Startup mute (ms)", &[("pt", "Silêncio ao iniciar (ms)"), ("es", "Silencio al iniciar (ms)")]),
    ("System audio", &[("pt", "Áudio do sistema"), ("es", "Audio del sistema")]),
    (
        "Filter voices in what you hear",
        &[("pt", "Filtrar vozes no que você ouve"), ("es", "Filtrar voces en lo que escucha")],
    ),
    (
        "Set a second virtual cable as Windows' playback device; the filtered sound plays on your speakers.",
        &[
            (
                "pt",
                "Defina um segundo cabo virtual como saída de som do Windows; o som filtrado toca nos seus alto-falantes.",
            ),
            (
                "es",
                "Ponga un segundo cable virtual como salida de sonido de Windows; el sonido filtrado se reproduce en sus altavoces.",
            ),
        ],
    ),
    ("Capture from", &[("pt", "Capturar de"), ("es", "Capturar de")]),
    ("Play on", &[("pt", "Tocar em"), ("es", "Reproducir en")]),
    ("Equalizer", &[("pt", "Equalizador"), ("es", "Ecualizador")]),
    ("Input", &[("pt", "Entrada"), ("es", "Entrada")]),
    ("Output", &[("pt", "Saída"), ("es", "Salida")]),
    ("Start", &[("pt", "Iniciar"), ("es", "Iniciar")]),
    ("Stop", &[("pt", "Parar"), ("es", "Detener")]),
    ("Running", &[("pt", "Funcionando"), ("es", "Funcionando")]),
    ("Stopped", &[("pt", "Parado"), ("es", "Detenido")]),
];

/// Minimal gettext `.po` reader: msgid/msgstr pairs with continuation lines.
fn parse_po(src: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let (mut id, mut st) = (String::new(), String::new());
    let mut cur: Option<bool> = None; // Some(true) = in msgid, Some(false) = msgstr
    let mut fuzzy = false;
    let flush = |id: &mut String, st: &mut String, fuzzy: bool, map: &mut HashMap<String, String>| {
        if !id.is_empty() && !fuzzy {
            map.insert(std::mem::take(id), std::mem::take(st));
        }
        id.clear();
        st.clear();
    };
    for line in src.lines() {
        let line = line.trim();
        if line.starts_with("#,") {
            fuzzy = line.contains("fuzzy");
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            flush(&mut id, &mut st, fuzzy, &mut map);
            id = unquote(rest);
            cur = Some(true);
        } else if line.starts_with("msgid_plural") {
            cur = None;
        } else if let Some(rest) = line.strip_prefix("msgstr ").or_else(|| line.strip_prefix("msgstr[0] ")) {
            st = unquote(rest);
            cur = Some(false);
        } else if line.starts_with('"') {
            match cur {
                Some(true) => id.push_str(&unquote(line)),
                Some(false) => st.push_str(&unquote(line)),
                None => {}
            }
        } else if line.is_empty() {
            flush(&mut id, &mut st, fuzzy, &mut map);
            fuzzy = false;
            cur = None;
        }
    }
    flush(&mut id, &mut st, fuzzy, &mut map);
    map
}

fn unquote(s: &str) -> String {
    let s = s.trim().trim_start_matches('"').trim_end_matches('"');
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_original_pt_br_catalogue() {
        let po = LOCALES.iter().find(|(c, _)| *c == "pt_BR").unwrap().1;
        let m = parse_po(po);
        assert_eq!(m.get("Noise reduction").map(String::as_str), Some("Redução de ruído"));
        assert_eq!(pick("pt-BR"), Some("pt_BR"));
        assert_eq!(pick("es-MX"), Some("es"));
    }
}
