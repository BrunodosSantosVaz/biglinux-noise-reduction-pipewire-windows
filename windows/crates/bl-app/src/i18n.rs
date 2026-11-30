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
    ("Adjust volume", &[("pt", "Ajustar volume"), ("es", "Ajustar volumen")]),
    ("Speak normally into the microphone…", &[("pt", "Fale normalmente no microfone…"), ("es", "Hable normalmente en el micrófono…")]),
    ("I did not hear you. Speak normally and try again.", &[("pt", "Não ouvi você. Fale normalmente e tente de novo."), ("es", "No le oí. Hable normalmente e inténtelo de nuevo.")]),
    ("Voice level", &[("pt", "Nível da voz"), ("es", "Nivel de la voz")]),
    ("Adjusted level", &[("pt", "Nível ajustado"), ("es", "Nivel ajustado")]),
    ("Not adjusted yet — measure this microphone.", &[("pt", "Ainda não ajustado — meça este microfone."), ("es", "Aún sin ajustar — mida este micrófono.")]),
    (
        "Raises a quiet voice and lowers a loud one, always between the minimum and the maximum below. 100% is the level “Adjust volume” found.",
        &[
            ("pt", "Sobe a voz baixa e abaixa a voz alta, sempre entre o mínimo e o máximo abaixo. 100% é o nível que o “Ajustar volume” encontrou."),
            ("es", "Sube la voz baja y baja la voz alta, siempre entre el mínimo y el máximo de abajo. 100% es el nivel que encontró “Ajustar volumen”."),
        ],
    ),
    ("Turn on in the speakers", &[("pt", "Ligar nos alto-falantes"), ("es", "Activar en los altavoces")]),
    ("Turn off in the speakers", &[("pt", "Desligar dos alto-falantes"), ("es", "Desactivar en los altavoces")]),
    ("The speakers pass their sound to the microphone filter", &[("pt", "Os alto-falantes passam o som para o filtro do microfone"), ("es", "Los altavoces pasan su sonido al filtro del micrófono")]),
    ("Echo cancellation is working.", &[("pt", "O cancelamento de eco está funcionando."), ("es", "La cancelación de eco está funcionando.")]),
    ("Waiting for sound from the speakers…", &[("pt", "Esperando som dos alto-falantes…"), ("es", "Esperando sonido de los altavoces…")]),
    ("Turn on the filter in the microphone to cancel the echo.", &[("pt", "Ligue o filtro no microfone para cancelar o eco."), ("es", "Active el filtro en el micrófono para cancelar el eco.")]),
    ("Echo cancellation needs a filter in the speakers too", &[("pt", "O cancelamento de eco precisa de um filtro nos alto-falantes também"), ("es", "La cancelación de eco necesita también un filtro en los altavoces")]),
    ("It only listens to what plays on", &[("pt", "Ele só escuta o que toca em"), ("es", "Solo escucha lo que suena en")]),
    ("Play some sound or wait a few seconds.", &[("pt", "Toque algum som ou espere alguns segundos."), ("es", "Reproduzca algún sonido o espere unos segundos.")]),
    (
        "Windows asks for administrator permission. The PC's sound stops for a few seconds while the audio service restarts. Headphones do not need this.",
        &[
            ("pt", "O Windows pede permissão de administrador. O som do PC para por alguns segundos enquanto o serviço de áudio reinicia. Fones de ouvido não precisam disso."),
            ("es", "Windows pide permiso de administrador. El sonido del PC se detiene unos segundos mientras se reinicia el servicio de audio. Los auriculares no lo necesitan."),
        ],
    ),
    ("Open", &[("pt", "Abrir"), ("es", "Abrir")]),
    ("Quit", &[("pt", "Sair"), ("es", "Salir")]),
    ("Microphone", &[("pt", "Microfone"), ("es", "Micrófono")]),
    ("AI method", &[("pt", "Método de IA"), ("es", "Método de IA")]),
    (
        "DFN3 with the lowest delay, for calls and games. It leaves a little more noise than DFN3.",
        &[
            ("pt", "DFN3 com o menor atraso, para chamadas e jogos. Deixa um pouco mais de ruído que o DFN3."),
            ("es", "DFN3 con el menor retraso, para llamadas y juegos. Deja un poco más de ruido que DFN3."),
        ],
    ),
    (
        "keeps quiet voices, more noise gets through",
        &[
            ("pt", "mantém vozes baixas, deixa passar mais ruído"),
            ("es", "conserva voces bajas, deja pasar más ruido"),
        ],
    ),
    (
        "mutes more noise, may cut faint words",
        &[
            ("pt", "silencia mais ruído, pode cortar palavras fracas"),
            ("es", "silencia más ruido, puede cortar palabras débiles"),
        ],
    ),
    ("Advanced adjustments", &[("pt", "Ajustes avançados"), ("es", "Ajustes avanzados")]),
    ("Minimum volume (%)", &[("pt", "Volume mínimo (%)"), ("es", "Volumen mínimo (%)")]),
    ("Maximum volume (%)", &[("pt", "Volume máximo (%)"), ("es", "Volumen máximo (%)")]),
    (
        "Raises a quiet voice and lowers a loud one, always between the minimum and the maximum below.",
        &[
            ("pt", "Sobe a voz baixa e abaixa a voz alta, sempre entre o mínimo e o máximo abaixo."),
            ("es", "Sube la voz baja y baja la voz alta, siempre entre el mínimo y el máximo de abajo."),
        ],
    ),
    (
        "How hard the pauses between words are muted. Higher mutes more. Not used while “Noise that still gets through” is on.",
        &[
            ("pt", "Quanto as pausas entre palavras são silenciadas. Mais alto silencia mais. Não vale enquanto “Ruídos que ainda passam” está ligado."),
            ("es", "Cuánto se silencian las pausas entre palabras. Más alto silencia más. No vale mientras “Ruidos que aún pasan” está activado."),
        ],
    ),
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
    // The APO, the virtual cable fallback and About.
    (
        "Your microphone",
        &[("pt", "Seu microfone"), ("es", "Su micrófono")],
    ),
    (
        "The filter is still on directly in this microphone, so the voice would be filtered twice.",
        &[("pt", "O filtro ainda está ligado direto neste microfone, então a voz seria filtrada duas vezes."), ("es", "El filtro sigue activo directamente en este micrófono, así que la voz se filtraría dos veces.")],
    ),
    (
        "Turn off in the microphone",
        &[("pt", "Desligar do microfone"), ("es", "Desactivar en el micrófono")],
    ),
    (
        "Windows did not accept the change. Details are in %ProgramData%\\FiltrarRuidos\\last-error.txt.",
        &[("pt", "O Windows não aceitou a mudança. Os detalhes estão em %ProgramData%\\FiltrarRuidos\\last-error.txt."), ("es", "Windows no aceptó el cambio. Los detalles están en %ProgramData%\\FiltrarRuidos\\last-error.txt.")],
    ),
    (
        "Administrator permission was not given.",
        &[("pt", "A permissão de administrador não foi dada."), ("es", "No se concedió el permiso de administrador.")],
    ),
    (
        "Applying… confirm Windows' permission request.",
        &[("pt", "Aplicando… confirme o pedido de permissão do Windows."), ("es", "Aplicando… confirme la solicitud de permiso de Windows.")],
    ),
    (
        "The PC's sound stops for a few seconds while Windows restarts its audio service.",
        &[("pt", "O som do PC para por alguns segundos enquanto o Windows reinicia o serviço de áudio."), ("es", "El sonido del PC se detiene unos segundos mientras Windows reinicia su servicio de audio.")],
    ),
    (
        "Working: the filter is on directly in the microphone",
        &[("pt", "Funcionando: o filtro está ligado direto no microfone"), ("es", "Funcionando: el filtro está activo directamente en el micrófono")],
    ),
    (
        "Discord, Meet, OBS and every other app already get the clean voice. In them, keep choosing your own microphone:",
        &[("pt", "Discord, Meet, OBS e todos os outros apps já recebem a voz limpa. Neles, continue escolhendo o seu próprio microfone:"), ("es", "Discord, Meet, OBS y todas las demás aplicaciones ya reciben la voz limpia. En ellas, siga eligiendo su propio micrófono:")],
    ),
    (
        "channels",
        &[("pt", "canais"), ("es", "canales")],
    ),
    (
        "The filter is passing the microphone through",
        &[("pt", "O filtro está deixando o microfone passar sem filtrar"), ("es", "El filtro está dejando pasar el micrófono sin filtrar")],
    ),
    (
        "The filter is not on in this microphone yet",
        &[("pt", "O filtro ainda não está ligado neste microfone"), ("es", "El filtro aún no está activo en este micrófono")],
    ),
    (
        "Turn it on once and every app gets the clean voice from",
        &[("pt", "Ligue uma vez e todos os apps passam a receber a voz limpa do"), ("es", "Actívelo una vez y todas las aplicaciones recibirán la voz limpia de")],
    ),
    (
        "Turn on in the microphone",
        &[("pt", "Ligar no microfone"), ("es", "Activar en el micrófono")],
    ),
    (
        "Windows asks for administrator permission. The PC's sound stops for a few seconds while the audio service restarts.",
        &[("pt", "O Windows vai pedir permissão de administrador. O som do PC para por alguns segundos enquanto o serviço de áudio reinicia."), ("es", "Windows pedirá permiso de administrador. El sonido del PC se detiene unos segundos mientras se reinicia el servicio de audio.")],
    ),
    (
        "Checking that Windows loaded the filter…",
        &[("pt", "Verificando se o Windows carregou o filtro…"), ("es", "Comprobando que Windows cargó el filtro…")],
    ),
    (
        "Speak into the microphone or wait a few seconds.",
        &[("pt", "Fale no microfone ou aguarde alguns segundos."), ("es", "Hable al micrófono o espere unos segundos.")],
    ),
    (
        "Audio enhancements are disabled for this microphone",
        &[("pt", "As melhorias de áudio estão desativadas neste microfone"), ("es", "Las mejoras de audio están desactivadas en este micrófono")],
    ),
    (
        "Windows skips every effect, this filter included (Sound settings → microphone → Advanced → “Disable all enhancements”).",
        &[("pt", "O Windows pula todos os efeitos, inclusive este filtro (Configurações de som → microfone → Avançado → “Desativar todos os aprimoramentos”)."), ("es", "Windows omite todos los efectos, incluido este filtro (Configuración de sonido → micrófono → Avanzado → “Deshabilitar todas las mejoras”).")],
    ),
    (
        "Turn on again",
        &[("pt", "Ligar de novo"), ("es", "Activar de nuevo")],
    ),
    (
        "Windows did not load the filter in this microphone",
        &[("pt", "O Windows não carregou o filtro neste microfone"), ("es", "Windows no cargó el filtro en este micrófono")],
    ),
    (
        "The filter component is not installed. Reinstall the app.",
        &[("pt", "O componente do filtro não está instalado. Reinstale o app."), ("es", "El componente del filtro no está instalado. Reinstale la aplicación.")],
    ),
    (
        "Some audio drivers do not accept effects from other programs, or the microphone is used in “raw” mode.",
        &[("pt", "Alguns drivers de áudio não aceitam efeitos de outros programas, ou o microfone está sendo usado no modo “bruto” (raw)."), ("es", "Algunos controladores de audio no aceptan efectos de otros programas, o el micrófono se usa en modo “sin procesar” (raw).")],
    ),
    (
        "Alternative: a virtual cable",
        &[("pt", "Alternativa: um cabo virtual"), ("es", "Alternativa: un cable virtual")],
    ),
    (
        "VB-CABLE is installed: the app can filter the voice and send it through the cable.",
        &[("pt", "O VB-CABLE está instalado: o app pode filtrar a voz e mandá-la pelo cabo."), ("es", "VB-CABLE está instalado: la aplicación puede filtrar la voz y enviarla por el cable.")],
    ),
    (
        "Use the virtual cable (VB-CABLE)",
        &[("pt", "Usar o cabo virtual (VB-CABLE)"), ("es", "Usar el cable virtual (VB-CABLE)")],
    ),
    (
        "Install VB-CABLE (free), restart the PC and choose “Virtual cable” here. In the other apps, the microphone is then “CABLE Output”.",
        &[("pt", "Instale o VB-CABLE (gratuito), reinicie o PC e escolha “Cabo virtual” aqui. Nos outros apps, o microfone passa a ser “CABLE Output”."), ("es", "Instale VB-CABLE (gratis), reinicie el PC y elija “Cable virtual” aquí. En las demás aplicaciones, el micrófono pasa a ser “CABLE Output”.")],
    ),
    (
        "Download VB-CABLE (free)",
        &[("pt", "Baixar o VB-CABLE (gratuito)"), ("es", "Descargar VB-CABLE (gratis)")],
    ),
    (
        "How the clean voice reaches the apps",
        &[("pt", "Como a voz limpa chega aos apps"), ("es", "Cómo llega la voz limpia a las aplicaciones")],
    ),
    (
        "Directly in the microphone (recommended)",
        &[("pt", "Direto no microfone (recomendado)"), ("es", "Directamente en el micrófono (recomendado)")],
    ),
    (
        "Virtual cable (VB-CABLE)",
        &[("pt", "Cabo virtual (VB-CABLE)"), ("es", "Cable virtual (VB-CABLE)")],
    ),
    (
        "Directly in the microphone (APO)",
        &[("pt", "Direto no microfone (APO)"), ("es", "Directamente en el micrófono (APO)")],
    ),
    (
        "working",
        &[("pt", "funcionando"), ("es", "funcionando")],
    ),
    (
        "off in this microphone",
        &[("pt", "desligado neste microfone"), ("es", "desactivado en este micrófono")],
    ),
    (
        "checking",
        &[("pt", "verificando"), ("es", "comprobando")],
    ),
    (
        "enhancements disabled",
        &[("pt", "melhorias desativadas"), ("es", "mejoras desactivadas")],
    ),
    (
        "not loaded by Windows",
        &[("pt", "não carregado pelo Windows"), ("es", "no cargado por Windows")],
    ),
    (
        "not installed",
        &[("pt", "não instalado"), ("es", "no instalado")],
    ),
    (
        "yes",
        &[("pt", "sim"), ("es", "sí")],
    ),
    (
        "no",
        &[("pt", "não"), ("es", "no")],
    ),
    (
        "Filter noise for Windows",
        &[("pt", "Filtrar ruídos para Windows"), ("es", "Filtrar ruidos para Windows")],
    ),
    (
        "System",
        &[("pt", "Sistema"), ("es", "Sistema")],
    ),
    (
        "Processor",
        &[("pt", "Processador"), ("es", "Procesador")],
    ),
    (
        "threads",
        &[("pt", "threads"), ("es", "hilos")],
    ),
    (
        "Memory",
        &[("pt", "Memória"), ("es", "Memoria")],
    ),
    (
        "Mode",
        &[("pt", "Modo"), ("es", "Modo")],
    ),
    (
        "Components",
        &[("pt", "Componentes"), ("es", "Componentes")],
    ),
    (
        "echo",
        &[("pt", "eco"), ("es", "eco")],
    ),
    (
        "Folder",
        &[("pt", "Pasta"), ("es", "Carpeta")],
    ),
    (
        "Version",
        &[("pt", "Versão"), ("es", "Versión")],
    ),
    (
        "Unofficial port of BigLinux's microphone noise reduction (DeepFilterNet3 and DPDFNet).",
        &[("pt", "Porte não oficial da redução de ruído do microfone do BigLinux (DeepFilterNet3 e DPDFNet)."), ("es", "Port no oficial de la reducción de ruido del micrófono de BigLinux (DeepFilterNet3 y DPDFNet).")],
    ),
    (
        "Developer",
        &[("pt", "Desenvolvedor"), ("es", "Desarrollador")],
    ),
    (
        "Project",
        &[("pt", "Projeto"), ("es", "Proyecto")],
    ),
    (
        "Repository",
        &[("pt", "Repositório"), ("es", "Repositorio")],
    ),
    (
        "Report a problem",
        &[("pt", "Reportar um problema"), ("es", "Informar un problema")],
    ),
    (
        "Original",
        &[("pt", "Original"), ("es", "Original")],
    ),
    (
        "BigLinux “Filter noise” (biglinux-noise-reduction-pipewire)",
        &[("pt", "“Filtrar ruídos” do BigLinux (biglinux-noise-reduction-pipewire)"), ("es", "“Filtrar ruidos” de BigLinux (biglinux-noise-reduction-pipewire)")],
    ),
    (
        "License",
        &[("pt", "Licença"), ("es", "Licencia")],
    ),
    (
        "System information",
        &[("pt", "Informações do sistema"), ("es", "Información del sistema")],
    ),
    (
        "Copy",
        &[("pt", "Copiar"), ("es", "Copiar")],
    ),
    (
        "Paste it in bug reports.",
        &[("pt", "Cole nos relatos de problema."), ("es", "Péguelo en los informes de errores.")],
    ),
    (
        "Directly in the microphone, echo cancellation is not available yet: the filter does not hear the speakers. Use headphones, or the virtual cable mode.",
        &[("pt", "Direto no microfone, o cancelamento de eco ainda não está disponível: o filtro não ouve os alto-falantes. Use fones de ouvido, ou o modo cabo virtual."), ("es", "Directamente en el micrófono, la cancelación de eco aún no está disponible: el filtro no oye los altavoces. Use auriculares, o el modo cable virtual.")],
    ),
    (
        "Noise reduction off",
        &[("pt", "Redução de ruído desligada"), ("es", "Reducción de ruido desactivada")],
    ),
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

    /// Every text of the window has a Portuguese translation, from the
    /// original catalogue or from WINDOWS_TEXT.
    #[test]
    fn every_window_text_is_translated_to_portuguese() {
        let po = parse_po(LOCALES.iter().find(|(c, _)| *c == "pt_BR").unwrap().1);
        let src = include_str!("gui.rs");
        let mut missing = Vec::new();
        let mut checked = 0;
        for (i, _) in src.match_indices("tr(") {
            let rest = src[i + 3..].trim_start();
            let Some(body) = rest.strip_prefix('"') else { continue };
            let mut id = String::new();
            let mut chars = body.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next() {
                        Some('n') => id.push('\n'),
                        Some(other) => id.push(other),
                        None => break,
                    },
                    c => id.push(c),
                }
            }
            checked += 1;
            let in_po = po.get(&id).is_some_and(|t| !t.is_empty());
            let in_windows = WINDOWS_TEXT
                .iter()
                .any(|(m, ts)| *m == id && ts.iter().any(|(l, _)| *l == "pt"));
            if !in_po && !in_windows {
                missing.push(id);
            }
        }
        assert!(checked > 80, "found only {checked} texts");
        assert!(missing.is_empty(), "untranslated: {missing:#?}");
    }
}
