//! Sound service — системные и UI звуки для Zapret GUI.
//! Порт паттерна WinUI3 `ElementSoundPlayer` из AppWatch-Rust
//! (`rust/appwatch-platform/src/sound.rs`).
//!
//! Два бэкенда:
//! - системные алиасы через Win32 `PlaySoundW` (winmm) — `SystemNotification`,
//!   `SystemExclamation`, `SystemAsterisk`, `SystemQuestion`;
//! - .raw PCM 48 кГц моно через `waveOut` — эквиваленты ассетов Windows
//!   `%SystemRoot%\Media\*_48000Hz.raw` (Invoke / Show / Hide / MoveNext /
//!   MovePrevious / GoBack).
//!
//! Всё воспроизведение асинхронное, в отдельном потоке, best-effort: звук
//! никогда не блокирует и не отменяет действие, которое его вызвал. На
//! не-Windows и при отсутствии аудио-устройства методы возвращают `false`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

/// WinUI3 `ElementSoundKind` эквиваленты — звуки, которые Windows уже shipping
/// для XAML/Xbox-приложений (`%SystemRoot%\Media\<Name>_48000Hz.raw`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiSound {
    /// Активация управления: клик кнопки, переключатель, пункт меню/палитра.
    #[default]
    Invoke,
    /// Открытие модального диалога / флайаута.
    Show,
    /// Закрытие модального диалога / флайаута.
    Hide,
    /// Навигация к следующему view.
    MoveNext,
    /// Навигация к предыдущему view.
    MovePrevious,
    /// Навигация «Назад».
    GoBack,
}

impl UiSound {
    /// Базовое имя ассета (`<Name>_48000Hz.raw`).
    pub fn file_stem(self) -> &'static str {
        match self {
            UiSound::Invoke => "Invoke",
            UiSound::Show => "Show",
            UiSound::Hide => "Hide",
            UiSound::MoveNext => "MoveNext",
            UiSound::MovePrevious => "MovePrevious",
            UiSound::GoBack => "GoBack",
        }
    }
}

/// Разрешить путь к UI-звуку, или `None` когда ОС не поставляет ассет
/// (нестандартная / N-версия Windows).
#[cfg(windows)]
fn ui_sound_path(stem: &str) -> Option<PathBuf> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let path = root.join("Media").join(format!("{stem}_48000Hz.raw"));
    path.is_file().then_some(path)
}

#[cfg(not(windows))]
fn ui_sound_path(_stem: &str) -> Option<PathBuf> {
    None
}

/// Воспроизвести raw 16-bit PCM на рабочем потоке через waveOut — без лимита
/// размера (Show ассет ~79 КБ, больше комфортного буфера PlaySound),
/// полностью асинхронно: вызов не блокируется на аудиоустройстве.
#[cfg(windows)]
fn play_pcm_async(samples: &[u8], channels: u16, rate: u32) -> bool {
    use windows::Win32::Media::Audio::{
        HWAVEOUT, WAVEFORMATEX, WAVEHDR, waveOutClose, waveOutOpen,
        waveOutPrepareHeader, waveOutUnprepareHeader, waveOutWrite,
    };
    use windows::Win32::Media::Audio::MIDI_WAVE_OPEN_TYPE;

    const MM_NOERROR: u32 = 0;
    const CALLBACK_NULL: MIDI_WAVE_OPEN_TYPE = MIDI_WAVE_OPEN_TYPE(0);
    const WHDR_DONE: u32 = 0x40;
    const WAVE_MAPPER_ID: u32 = u32::MAX;

    let data = samples.to_vec();
    std::thread::Builder::new()
        .name("zapret-gui ui-sound".to_string())
        .spawn(move || {
            // SAFETY: устройство и заголовок живут целиком внутри этого потока;
            // буфер сэмплов принадлежит замыканию и переживает все ссылки.
            unsafe {
                let fmt = WAVEFORMATEX {
                    wFormatTag: 1, // WAVE_FORMAT_PCM
                    nChannels: channels,
                    nSamplesPerSec: rate,
                    nAvgBytesPerSec: rate * u32::from(channels) * 2,
                    nBlockAlign: channels.saturating_mul(2),
                    wBitsPerSample: 16,
                    cbSize: 0,
                };
                let mut out = HWAVEOUT::default();
                if waveOutOpen(
                    Some(&mut out),
                    WAVE_MAPPER_ID,
                    &fmt,
                    None,
                    None,
                    CALLBACK_NULL,
                ) != MM_NOERROR
                {
                    return;
                }
                let mut header = WAVEHDR {
                    lpData: windows::core::PSTR(data.as_ptr() as *mut _),
                    dwBufferLength: data.len() as u32,
                    dwBytesRecorded: 0,
                    dwUser: 0,
                    dwFlags: 0,
                    dwLoops: 0,
                    lpNext: std::ptr::null_mut(),
                    reserved: 0,
                };
                let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
                if waveOutPrepareHeader(out, &mut header, hdr_size) == MM_NOERROR {
                    if waveOutWrite(out, &mut header, hdr_size) == MM_NOERROR {
                        let deadline =
                            std::time::Instant::now() + std::time::Duration::from_secs(3);
                        while std::time::Instant::now() < deadline {
                            if header.dwFlags & WHDR_DONE != 0 {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                    }
                    let _ = waveOutUnprepareHeader(out, &mut header, hdr_size);
                }
                let _ = waveOutClose(out);
            }
        })
        .is_ok()
}

#[cfg(not(windows))]
fn play_pcm_async(_samples: &[u8], _channels: u16, _rate: u32) -> bool {
    false
}

/// Звуковой сервис. Создаётся дешёво; все методы best-effort.
pub struct SoundService;

impl SoundService {
    pub fn new() -> Self {
        Self
    }

    /// Воспроизвести звуковой файл по пути (асинхронно, не блокирующе).
    /// Возвращает `true`, когда Windows приняла запрос.
    #[cfg(windows)]
    pub fn play_file(&self, path: &str) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
        use windows::core::PCWSTR;

        if path.is_empty() || !std::path::Path::new(path).is_file() {
            return false;
        }
        let wide = to_wide(OsStr::new(path));
        let flags = SND_FILENAME | SND_ASYNC | SND_NODEFAULT;
        unsafe { PlaySoundW(PCWSTR(wide.as_ptr()), None, flags).as_bool() }
    }

    #[cfg(not(windows))]
    pub fn play_file(&self, _path: &str) -> bool {
        false
    }

    /// Системный звук уведомления (асинхронно).
    #[cfg(windows)]
    pub fn play_notification(&self) -> bool {
        play_alias("SystemNotification") || play_alias("SystemAsterisk")
    }

    #[cfg(not(windows))]
    pub fn play_notification(&self) -> bool {
        false
    }

    /// Системный звук восклицания (асинхронно).
    #[cfg(windows)]
    pub fn play_exclamation(&self) -> bool {
        play_alias("SystemExclamation")
    }

    #[cfg(not(windows))]
    pub fn play_exclamation(&self) -> bool {
        false
    }

    /// Системный звук звездочки (асинхронно).
    #[cfg(windows)]
    pub fn play_asterisk(&self) -> bool {
        play_alias("SystemAsterisk")
    }

    #[cfg(not(windows))]
    pub fn play_asterisk(&self) -> bool {
        false
    }

    /// Системный звук вопроса (асинхронно).
    #[cfg(windows)]
    pub fn play_question(&self) -> bool {
        play_alias("SystemQuestion")
    }

    #[cfg(not(windows))]
    pub fn play_question(&self) -> bool {
        false
    }

    /// Один из WinUI3 `ElementSoundPlayer` UI-звуков — .raw ассеты из
    /// `%SystemRoot%\Media` (16-bit PCM моно 48 кГц). Best-effort: возвращает
    /// `false` когда ассет отсутствует или нет аудиоустройства; вызыватели
    /// игнорируют результат (UI-звуки никогда не ломают действие).
    pub fn play_ui_sound(&self, sound: UiSound) -> bool {
        if cfg!(windows) {
            let Some(path) = ui_sound_path(sound.file_stem()) else {
                return false;
            };
            let Ok(data) = std::fs::read(&path) else {
                return false;
            };
            play_pcm_async(&data, 1, 48000)
        } else {
            let _ = sound;
            false
        }
    }
}

impl Default for SoundService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
fn play_alias(alias: &str) -> bool {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    use windows::core::PCWSTR;
    let wide = to_wide(OsStr::new(alias));
    let flags = SND_ALIAS | SND_ASYNC | SND_NODEFAULT;
    unsafe { PlaySoundW(PCWSTR(wide.as_ptr()), None, flags).as_bool() }
}

#[cfg(not(windows))]
fn play_alias(_alias: &str) -> bool {
    false
}

fn to_wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_creates_service() {
        let _svc = SoundService::new();
    }

    #[test]
    fn empty_or_missing_file_returns_false() {
        let svc = SoundService::new();
        assert!(!svc.play_file(""));
        assert!(!svc.play_file(r"C:\definitely\missing\zapret_gui_sound.wav"));
    }

    #[test]
    fn play_notification_does_not_panic() {
        let svc = SoundService::new();
        let _ = svc.play_notification();
    }

    #[test]
    fn play_exclamation_does_not_panic() {
        let svc = SoundService::new();
        let _ = svc.play_exclamation();
    }

    #[test]
    fn play_asterisk_does_not_panic() {
        let svc = SoundService::new();
        let _ = svc.play_asterisk();
    }

    #[test]
    fn play_question_does_not_panic() {
        let svc = SoundService::new();
        let _ = svc.play_question();
    }

    #[test]
    fn ui_sound_stems_match_windows_assets() {
        assert_eq!(UiSound::Invoke.file_stem(), "Invoke");
        assert_eq!(UiSound::Show.file_stem(), "Show");
        assert_eq!(UiSound::Hide.file_stem(), "Hide");
        assert_eq!(UiSound::MoveNext.file_stem(), "MoveNext");
        assert_eq!(UiSound::MovePrevious.file_stem(), "MovePrevious");
        assert_eq!(UiSound::GoBack.file_stem(), "GoBack");
    }

    #[test]
    fn ui_sound_path_resolves_on_standard_install() {
        // Каждый ассет набора WinUI3 поставляется с Windows; на стандартной
        // установке все шесть должны разрешаться.
        for sound in [
            UiSound::Invoke,
            UiSound::Show,
            UiSound::Hide,
            UiSound::MoveNext,
            UiSound::MovePrevious,
            UiSound::GoBack,
        ] {
            assert!(
                ui_sound_path(sound.file_stem()).is_some(),
                "{:?} asset missing",
                sound
            );
        }
    }

    #[test]
    fn ui_sound_play_never_panics() {
        let svc = SoundService::new();
        let _ = svc.play_ui_sound(UiSound::Invoke);
    }
}
