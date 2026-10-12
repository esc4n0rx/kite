//! Modelo dos downloads: estados, nome de arquivo seguro, resolução de conflitos de nome e
//! medidas de progresso (velocidade/tempo restante). Lógica pura, sem WebView2 nem disco
//! (o teste de existência de arquivo entra por parâmetro).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::tabs::model::TabId;

pub type DownloadId = i64;

/// Tamanho máximo do nome do arquivo (o Windows aceita 255 por componente; sobra folga para o
/// sufixo ` (n)` e para o caminho total).
const MAX_NAME_LEN: usize = 200;
/// Nomes que o Windows reserva (com ou sem extensão).
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
/// Extensões que executam código: "Abrir" mostra o arquivo na pasta em vez de rodá-lo.
const EXECUTABLE: [&str; 20] = [
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf",
    "lnk", "jar", "reg", "hta", "cpl", "msc", "appx",
];
/// Extensões duplas que ficam juntas ao numerar (`a.tar.gz` → `a (1).tar.gz`).
const DOUBLE_EXTENSIONS: [&str; 4] = [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    InProgress,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl DownloadState {
    /// Terminou (não muda mais).
    pub fn is_final(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }

    /// Ainda ocupa a aba (impede suspendê-la).
    pub fn is_active(self) -> bool {
        matches!(self, Self::InProgress | Self::Paused)
    }

    /// Texto guardado no banco.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "in_progress" => Self::InProgress,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// Um download como a UI o enxerga.
#[derive(Debug, Clone, Serialize)]
pub struct Download {
    pub id: DownloadId,
    pub url: String,
    pub file_name: String,
    /// Caminho completo do arquivo (final, ou o do `.crdownload` enquanto baixa).
    pub path: String,
    /// `None` quando o servidor não informa o tamanho.
    pub total: Option<u64>,
    pub received: u64,
    pub state: DownloadState,
    pub error: Option<String>,
    pub mime: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    /// Bytes por segundo (média móvel); só faz sentido `InProgress`.
    pub speed: u64,
    /// Segundos restantes estimados.
    pub eta_secs: Option<u64>,
    /// Aba de origem (nunca vai para a UI; serve para proteger a aba da suspensão).
    #[serde(skip)]
    pub tab: Option<TabId>,
}

impl Download {
    /// Fração 0..=1 quando o tamanho é conhecido (a UI calcula a dela; aqui só os testes).
    #[cfg(test)]
    pub fn fraction(&self) -> Option<f64> {
        self.total
            .filter(|&t| t > 0)
            .map(|t| (self.received as f64 / t as f64).clamp(0.0, 1.0))
    }

    /// Aplica o progresso lido do WebView2. Estados finais não mudam mais.
    pub fn apply_progress(&mut self, received: u64, total: Option<u64>) {
        if self.state.is_final() {
            return;
        }
        self.received = received;
        if total.is_some() {
            self.total = total;
        }
    }

    /// Passa para um estado final e zera o que só vale durante o download.
    pub fn finish(&mut self, state: DownloadState, error: Option<String>, now_ms: i64) {
        if self.state.is_final() {
            return;
        }
        debug_assert!(state.is_final());
        self.state = state;
        self.error = error;
        self.finished_at = Some(now_ms);
        self.speed = 0;
        self.eta_secs = None;
        if state == DownloadState::Completed {
            self.received = self.total.unwrap_or(self.received);
        }
    }
}

/// Deixa só o que é seguro como nome de arquivo no Windows: sem separadores nem caracteres
/// proibidos, sem espaços/pontos nas pontas, sem nomes reservados, com tamanho limitado (a
/// extensão é preservada). Nunca devolve vazio.
pub fn sanitize_file_name(name: &str) -> String {
    // Só o último componente: `..\..\x.exe` ou `a/b.txt` viram `x.exe` / `b.txt`.
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Só espaços no começo e espaços/pontos no fim incomodam o Windows (`.gitignore` é válido).
    let cleaned = cleaned.trim_start_matches(' ').trim_end_matches([' ', '.']);
    if cleaned.is_empty() {
        return "download".to_owned();
    }
    let (stem, ext) = split_extension(cleaned);
    let stem = if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        format!("_{stem}")
    } else {
        stem.to_owned()
    };
    let budget = MAX_NAME_LEN.saturating_sub(ext.chars().count());
    let stem: String = stem.chars().take(budget.max(1)).collect();
    let stem = stem.trim_end_matches([' ', '.']);
    let stem = if stem.is_empty() { "download" } else { stem };
    format!("{stem}{ext}")
}

/// `("relatorio", ".pdf")`, `("a", ".tar.gz")`, `("LEIAME", "")`, `(".bashrc", "")`.
fn split_extension(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for double in DOUBLE_EXTENSIONS {
        if lower.ends_with(double) && name.len() > double.len() {
            let at = name.len() - double.len();
            return (&name[..at], &name[at..]);
        }
    }
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

/// Caminho livre em `dir` para `name`: se já existe (ou está reservado por outro download em
/// andamento), numera `arquivo (1).ext`, `arquivo (2).ext`...
pub fn unique_path(dir: &Path, name: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let name = sanitize_file_name(name);
    let first = dir.join(&name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = split_extension(&name);
    (1u32..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|candidate| !taken(candidate))
        .expect("sempre existe um número livre")
}

/// "Abrir" não deve executar esse arquivo.
pub fn is_executable(file_name: &str) -> bool {
    Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXECUTABLE.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Velocidade por média móvel exponencial sobre amostras de (instante, bytes recebidos).
#[derive(Debug, Clone, Copy)]
pub struct SpeedMeter {
    last: Option<(Instant, u64)>,
    bps: f64,
}

/// Peso da amostra nova (0..1): alto reage rápido, baixo suaviza.
const SPEED_ALPHA: f64 = 0.3;
/// Amostras mais próximas que isso são ignoradas (ruído de divisão por intervalos minúsculos).
const MIN_SAMPLE_GAP: Duration = Duration::from_millis(100);

impl SpeedMeter {
    pub fn new() -> Self {
        Self {
            last: None,
            bps: 0.0,
        }
    }

    /// Registra uma amostra e devolve a velocidade atual em bytes/s.
    pub fn sample(&mut self, now: Instant, received: u64) -> u64 {
        match self.last {
            None => self.last = Some((now, received)),
            Some((at, bytes)) => {
                let gap = now.saturating_duration_since(at);
                if gap >= MIN_SAMPLE_GAP {
                    let instant = received.saturating_sub(bytes) as f64 / gap.as_secs_f64();
                    self.bps = if self.bps == 0.0 {
                        instant
                    } else {
                        SPEED_ALPHA * instant + (1.0 - SPEED_ALPHA) * self.bps
                    };
                    self.last = Some((now, received));
                }
            }
        }
        self.bps as u64
    }

    /// Pausa ou retomada: recomeça a medir sem contar o intervalo parado.
    pub fn reset(&mut self) {
        self.last = None;
        self.bps = 0.0;
    }
}

impl Default for SpeedMeter {
    fn default() -> Self {
        Self::new()
    }
}

/// Segundos que faltam, se o tamanho e a velocidade são conhecidos.
pub fn eta_secs(total: Option<u64>, received: u64, speed: u64) -> Option<u64> {
    let total = total?;
    (speed > 0).then(|| total.saturating_sub(received).div_ceil(speed))
}

/// Limita a frequência de avisos à UI (o WebView2 avisa o progresso com muita frequência).
#[derive(Debug, Clone, Copy)]
pub struct EmitGate {
    last: Option<Instant>,
    every: Duration,
}

impl EmitGate {
    pub fn new(every: Duration) -> Self {
        Self { last: None, every }
    }

    /// `true` no máximo uma vez por intervalo; `force` (mudança de estado) sempre passa.
    pub fn allow(&mut self, now: Instant, force: bool) -> bool {
        let due = self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= self.every);
        if due || force {
            self.last = Some(now);
        }
        due || force
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn sample(state: DownloadState) -> Download {
        Download {
            id: 1,
            url: "https://a.com/f.zip".into(),
            file_name: "f.zip".into(),
            path: "C:\\x\\f.zip".into(),
            total: Some(1000),
            received: 0,
            state,
            error: None,
            mime: "application/zip".into(),
            started_at: 0,
            finished_at: None,
            speed: 500,
            eta_secs: Some(2),
            tab: None,
        }
    }

    #[test]
    fn sanitize_keeps_normal_names() {
        for ok in [
            "relatorio.pdf",
            "foto 1.JPG",
            "arquivo.tar.gz",
            "LEIAME",
            "ação-ç.txt",
        ] {
            assert_eq!(sanitize_file_name(ok), ok);
        }
    }

    #[test]
    fn sanitize_strips_paths_and_forbidden_characters() {
        assert_eq!(
            sanitize_file_name("..\\..\\windows\\system32\\x.exe"),
            "x.exe"
        );
        assert_eq!(sanitize_file_name("/etc/passwd"), "passwd");
        assert_eq!(
            sanitize_file_name("a<b>c:d\"e|f?g*h.txt"),
            "a_b_c_d_e_f_g_h.txt"
        );
        assert_eq!(sanitize_file_name("nome\u{0}\u{7}.txt"), "nome__.txt");
    }

    #[test]
    fn sanitize_fixes_edges_windows_dislikes() {
        assert_eq!(sanitize_file_name("  relatorio.pdf  "), "relatorio.pdf");
        assert_eq!(sanitize_file_name("arquivo."), "arquivo");
        assert_eq!(sanitize_file_name("..."), "download");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("   "), "download");
        assert_eq!(sanitize_file_name("../"), "download");
    }

    #[test]
    fn sanitize_defuses_reserved_names() {
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_file_name("Com3.log"), "_Com3.log");
        assert_eq!(
            sanitize_file_name("console.txt"),
            "console.txt",
            "só o nome inteiro é reservado"
        );
    }

    #[test]
    fn sanitize_limits_length_but_keeps_the_extension() {
        let long = format!("{}.pdf", "a".repeat(500));
        let clean = sanitize_file_name(&long);
        assert!(clean.chars().count() <= MAX_NAME_LEN);
        assert!(clean.ends_with(".pdf"));
        let tar = format!("{}.tar.gz", "b".repeat(500));
        assert!(sanitize_file_name(&tar).ends_with(".tar.gz"));
    }

    #[test]
    fn dotfiles_keep_their_name() {
        assert_eq!(sanitize_file_name(".gitignore"), ".gitignore");
        assert_eq!(split_extension(".gitignore"), (".gitignore", ""));
    }

    fn taken_from(existing: &[&str]) -> impl Fn(&Path) -> bool {
        let set: HashSet<PathBuf> = existing.iter().map(PathBuf::from).collect();
        move |p: &Path| set.contains(p)
    }

    #[test]
    fn unique_path_returns_the_plain_name_when_free() {
        let path = unique_path(Path::new("D"), "a.zip", &taken_from(&[]));
        assert_eq!(path, Path::new("D").join("a.zip"));
    }

    #[test]
    fn unique_path_numbers_conflicts() {
        let taken = taken_from(&["D/a.zip", "D/a (1).zip", "D/a (2).zip"]);
        let path = unique_path(Path::new("D"), "a.zip", &taken);
        assert_eq!(path, Path::new("D").join("a (3).zip"));
    }

    #[test]
    fn unique_path_handles_no_extension_and_double_extensions() {
        let taken = taken_from(&["D/LEIAME", "D/pacote.tar.gz"]);
        assert_eq!(
            unique_path(Path::new("D"), "LEIAME", &taken),
            Path::new("D").join("LEIAME (1)")
        );
        assert_eq!(
            unique_path(Path::new("D"), "pacote.tar.gz", &taken),
            Path::new("D").join("pacote (1).tar.gz")
        );
    }

    #[test]
    fn unique_path_sanitizes_before_checking() {
        let taken = taken_from(&["D/x.exe"]);
        let path = unique_path(Path::new("D"), "..\\..\\x.exe", &taken);
        assert_eq!(
            path,
            Path::new("D").join("x (1).exe"),
            "não escapa da pasta"
        );
    }

    #[test]
    fn executables_are_not_opened_directly() {
        for name in [
            "setup.EXE",
            "a.bat",
            "x.ps1",
            "atalho.lnk",
            "app.msi",
            "run.js",
        ] {
            assert!(is_executable(name), "{name}");
        }
        for name in ["foto.jpg", "doc.pdf", "musica.mp3", "LEIAME", "arquivo.zip"] {
            assert!(!is_executable(name), "{name}");
        }
    }

    #[test]
    fn state_text_round_trips_and_classifies() {
        for state in [
            DownloadState::InProgress,
            DownloadState::Paused,
            DownloadState::Completed,
            DownloadState::Cancelled,
            DownloadState::Failed,
        ] {
            assert_eq!(DownloadState::parse(state.as_str()), Some(state));
        }
        assert_eq!(DownloadState::parse("lixo"), None);
        assert!(DownloadState::Completed.is_final() && !DownloadState::Paused.is_final());
        assert!(DownloadState::Paused.is_active() && !DownloadState::Failed.is_active());
    }

    #[test]
    fn progress_updates_only_while_not_final() {
        let mut d = sample(DownloadState::InProgress);
        d.apply_progress(400, Some(1000));
        assert_eq!(d.received, 400);
        assert_eq!(d.fraction(), Some(0.4));
        d.finish(DownloadState::Cancelled, None, 9);
        d.apply_progress(900, Some(1000));
        assert_eq!(d.received, 400, "cancelado não anda mais");
        d.finish(DownloadState::Completed, None, 10);
        assert_eq!(d.state, DownloadState::Cancelled, "estado final não muda");
    }

    #[test]
    fn finishing_clears_live_data_and_completes_to_the_full_size() {
        let mut d = sample(DownloadState::InProgress);
        d.apply_progress(990, Some(1000));
        d.finish(DownloadState::Completed, None, 5);
        assert_eq!(d.received, 1000);
        assert_eq!((d.speed, d.eta_secs, d.finished_at), (0, None, Some(5)));
        let mut failed = sample(DownloadState::InProgress);
        failed.apply_progress(300, Some(1000));
        failed.finish(DownloadState::Failed, Some("rede".into()), 6);
        assert_eq!(failed.received, 300, "falha não finge que terminou");
        assert_eq!(failed.error.as_deref(), Some("rede"));
    }

    #[test]
    fn fraction_is_none_without_a_known_size() {
        let mut d = sample(DownloadState::InProgress);
        d.total = None;
        assert_eq!(d.fraction(), None);
        d.total = Some(0);
        assert_eq!(d.fraction(), None);
        d.total = Some(100);
        d.received = 500;
        assert_eq!(d.fraction(), Some(1.0), "nunca passa de 100%");
    }

    #[test]
    fn speed_is_the_rate_between_samples_and_smooths_changes() {
        let t0 = Instant::now();
        let mut meter = SpeedMeter::new();
        assert_eq!(meter.sample(t0, 0), 0, "primeira amostra só marca o início");
        let one = meter.sample(t0 + Duration::from_secs(1), 1_000_000);
        assert_eq!(one, 1_000_000);
        // Uma amostra lenta puxa a média para baixo, mas não de uma vez.
        let two = meter.sample(t0 + Duration::from_secs(2), 1_100_000);
        assert!(two < 1_000_000 && two > 100_000, "{two}");
    }

    #[test]
    fn speed_ignores_samples_that_are_too_close_and_resets_on_pause() {
        let t0 = Instant::now();
        let mut meter = SpeedMeter::new();
        meter.sample(t0, 0);
        meter.sample(t0 + Duration::from_secs(1), 500);
        let before = meter.sample(
            t0 + Duration::from_secs(1) + Duration::from_millis(10),
            99_999,
        );
        assert_eq!(before, 500, "amostra a 10 ms é ruído");
        meter.reset();
        assert_eq!(meter.sample(t0 + Duration::from_secs(60), 1000), 0);
    }

    #[test]
    fn eta_needs_total_and_speed() {
        assert_eq!(eta_secs(Some(1000), 400, 100), Some(6));
        assert_eq!(
            eta_secs(Some(1001), 400, 100),
            Some(7),
            "arredonda para cima"
        );
        assert_eq!(eta_secs(None, 400, 100), None);
        assert_eq!(eta_secs(Some(1000), 400, 0), None);
        assert_eq!(eta_secs(Some(1000), 2000, 100), Some(0));
    }

    #[test]
    fn the_gate_limits_updates_but_lets_state_changes_through() {
        let t0 = Instant::now();
        let mut gate = EmitGate::new(Duration::from_millis(250));
        assert!(gate.allow(t0, false));
        assert!(!gate.allow(t0 + Duration::from_millis(100), false));
        assert!(
            gate.allow(t0 + Duration::from_millis(120), true),
            "força passa"
        );
        assert!(
            !gate.allow(t0 + Duration::from_millis(300), false),
            "a força reiniciou o intervalo"
        );
        assert!(gate.allow(t0 + Duration::from_millis(400), false));
    }
}
