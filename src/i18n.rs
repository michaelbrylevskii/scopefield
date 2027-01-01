use std::sync::atomic::{AtomicBool, Ordering};

use crate::settings::Language;

static RUSSIAN: AtomicBool = AtomicBool::new(false);

pub fn set_language(language: Language) {
    let russian = match language {
        Language::System => gtk::glib::language_names().first().is_some_and(|locale| {
            locale == "ru" || locale.starts_with("ru_") || locale.starts_with("ru.")
        }),
        Language::English => false,
        Language::Russian => true,
    };
    RUSSIAN.store(russian, Ordering::Relaxed);
}

pub fn tr(message: &'static str) -> &'static str {
    if !RUSSIAN.load(Ordering::Relaxed) {
        return message;
    }
    match message {
        "Appearance" => "Оформление",
        "Theme" => "Тема",
        "System" => "Системная",
        "Light" => "Светлая",
        "Dark" => "Тёмная",
        "Language" => "Язык",
        "Applies the next time you open Scopefield" => {
            "Применится при следующем запуске Scopefield"
        }
        "Capture files" => "Файлы съёмки",
        "Photo folder" => "Папка для фото",
        "Video folder" => "Папка для видео",
        "File naming" => "Имена файлов",
        "Date and time" => "Дата и время",
        "Profile and date" => "Профиль и дата",
        "Counter" => "Счётчик",
        "File prefix" => "Префикс файла",
        "Example filename" => "Пример имени файла",
        "Profiles" => "Профили",
        "Use up to 50 characters" => "До 50 символов в названии",
        "Profile name" => "Имя профиля",
        "Rename" => "Переименовать",
        "Manage profiles" => "Управление профилями",
        "Save profile (Ctrl+Shift+S)" => "Сохранить профиль (Ctrl+Shift+S)",
        "Save" => "Сохранить",
        "Save as…" => "Сохранить как…",
        "Rename…" => "Переименовать…",
        "Discard changes" => "Отменить изменения",
        "Delete profile…" => "Удалить профиль…",
        "Unsaved changes" => "Есть несохранённые изменения",
        "No unsaved changes" => "Все изменения сохранены",
        "Profile saved" => "Профиль сохранён",
        "Save profile changes?" => "Сохранить изменения профиля?",
        "Discarding will lose your changes to this profile." => {
            "Если сбросить изменения, они будут потеряны."
        }
        "Discard" => "Сбросить",
        "Rename profile" => "Переименовать профиль",
        "Save as a new profile" => "Сохранить как новый профиль",
        "Delete profile?" => "Удалить профиль?",
        "Discard changes?" => "Сбросить изменения?",
        "The profile and its changes will be removed. Your captures will be kept." => {
            "Профиль будет удалён. Фото и видео останутся на диске."
        }
        "The saved camera settings will be reapplied." => {
            "Камера вернётся к настройкам из профиля."
        }
        "Dynamic frame rate" => "Динамическая частота кадров",
        "Backlight compensation" => "Компенсация засветки",
        "Reset" => "Сбросить",
        "Reset image settings to camera defaults" => "Вернуть настройки изображения по умолчанию",
        "Reset image settings?" => "Сбросить настройки изображения?",
        "Use the camera’s default image settings. Save the profile to keep them." => {
            "Камера применит стандартные настройки изображения. Чтобы оставить их, сохрани профиль."
        }
        "Camera settings unavailable" => "Настройки камеры недоступны",
        "Some settings could not be reset" => "Часть настроек сбросить не удалось",
        "Camera off" => "Камера выключена",
        "Choose a camera" => "Выбрать камеру",
        "Choose a camera…" => "Выбрать камеру…",
        "Profile camera disconnected" => "Камера профиля отключена",
        "Connect a USB camera to continue." => "Подключи USB-камеру.",
        "Reconnect it or choose another camera below." => {
            "Подключи её или выбери другую камеру ниже."
        }
        "Choose a camera to start the preview." => "Выбери камеру для предпросмотра.",
        "Delete" => "Удалить",
        "Current profile" => "Текущий профиль",
        "Choose an output folder" => "Выбрать папку для сохранения",
        "Choose" => "Выбрать",
        "Use default folder" => "Стандартная папка",
        "Enter a profile name" => "Введи имя профиля",
        "A profile already uses this name" => "Профиль с таким именем уже есть",
        "Settings" => "Настройки",
        "About Scopefield" => "О Scopefield",
        "with Codex" => "совместно с Codex",
        "Built in collaboration with Codex" => "Разработано совместно с Codex",
        "Camera settings" => "Настройки камеры",
        "Hide camera settings" => "Скрыть настройки камеры",
        "Camera" => "Камера",
        "Resolution" => "Разрешение",
        "Frame rate" => "Частота кадров",
        "Pixel format" => "Формат кадра",
        "Retry camera" => "Попробовать снова",
        "Take photo (Ctrl+S)" => "Сделать фото (Ctrl+S)",
        "Take photo" => "Сделать фото",
        "Start recording (Ctrl+R)" => "Начать запись (Ctrl+R)",
        "Stop recording" => "Остановить запись",
        "Stop recording (Ctrl+R)" => "Остановить запись (Ctrl+R)",
        "Record video" => "Записать видео",
        "Photo and video" => "Фото и видео",
        "Photo format" => "Формат фото",
        "Video format" => "Формат видео",
        "Video codec" => "Видеокодек",
        "Audio codec" => "Аудиокодек",
        "Audio input" => "Аудиовход",
        "No audio" => "Без звука",
        "System default input" => "Системный по умолчанию",
        "Saved audio input" => "Сохранённый аудиовход",
        "Test tone" => "Тестовый тон",
        "Unavailable" => "недоступно",
        "Unavailable container" => "Формат видео недоступен",
        "Unavailable video codec" => "Видеокодек недоступен",
        "Unavailable audio codec" => "Аудиокодек недоступен",
        "Choose an available audio input or turn audio off" => {
            "Выбери доступный аудиовход или отключи звук"
        }
        "The audio recorder did not start" => "Аудиозапись не запустилась",
        "No supported capture modes" => "Нет поддерживаемых режимов захвата",
        "Try another camera." => "Выбери другую камеру.",
        "Could not open camera" => "Не удалось открыть камеру",
        "No camera selected" => "Камера не выбрана",
        "Connect a USB camera or choose an available camera." => {
            "Подключи USB-камеру или выбери доступную."
        }
        "Automatic" => "Авто",
        "Camera unavailable" => "Камера недоступна",
        "Camera stopped" => "Камера остановилась",
        "Reconnect the camera or select another mode." => {
            "Переподключи камеру или выбери другой режим."
        }
        "Starting camera…" => "Запуск камеры…",
        "Could not start camera" => "Не удалось запустить камеру",
        "No frames received" => "Камера не передаёт кадры",
        "Try reconnecting the camera or choosing another mode." => {
            "Переподключи камеру или выбери другой режим."
        }
        "Waiting for a camera frame" => "Ожидание кадра с камеры",
        "No camera is active" => "Камера не запущена",
        "Saved" => "Сохранено",
        "Photo could not be saved" => "Не удалось сохранить фото",
        "Video could not be saved" => "Не удалось сохранить видео",
        "Settings could not be saved" => "Не удалось сохранить настройки",
        "Settings could not be read" => "Не удалось прочитать настройки",
        "Could not record video" => "Не удалось начать запись",
        "Recording stopped" => "Запись остановилась",
        "dropped frames" => "пропущено кадров",
        "Saving…" => "Сохранение…",
        "Test pattern" => "Тестовое изображение",
        "Image" => "Изображение",
        "Exposure mode" => "Режим экспозиции",
        "Exposure time" => "Выдержка",
        "Manual" => "Ручной",
        "Shutter priority" => "Приоритет выдержки",
        "Aperture priority" => "Приоритет диафрагмы",
        "Units of 100 µs" => "В единицах по 100 мкс",
        "Automatic gain" => "Автоусиление",
        "Gain" => "Усиление",
        "Automatic white balance" => "Автобаланс белого",
        "White balance" => "Баланс белого",
        "Autofocus" => "Автофокус",
        "Focus" => "Фокус",
        "Flicker reduction" => "Подавление мерцания",
        "Off" => "Выкл.",
        "50 Hz" => "50 Гц",
        "60 Hz" => "60 Гц",
        "Brightness" => "Яркость",
        "Contrast" => "Контраст",
        "Sharpness" => "Резкость",
        "Some camera adjustments could not be restored" => {
            "Часть настроек изображения не удалось восстановить"
        }
        "Could not change camera setting" => "Не удалось изменить настройку камеры",
        "Shutter" => "Затвор",
        "Cable button" => "Кнопка на кабеле",
        "Detect" => "Определить",
        "Use standard camera button" => "Использовать стандартную кнопку камеры",
        "Single press" => "Одиночное",
        "Double press" => "Двойное",
        "Hold" => "Удержание",
        "F9 simulates the cable button" => "F9 имитирует кнопку на кабеле",
        "Select a USB camera" => "Выбери USB-камеру",
        "Press the button on the cable" => "Нажми кнопку на кабеле",
        "Button ready" => "Кнопка готова",
        "Access to the camera input device is denied" => "Нет доступа к устройству ввода камеры",
        "Detect the button to bind it" => "Определи кнопку, чтобы назначить её",
        "No button found for this camera" => "Кнопка камеры не обнаружена",
        "No button press detected" => "Нажатие кнопки не обнаружено",
        "Cancel" => "Отмена",
        "Start or stop recording" => "Начать или остановить запись",
        "Record while held" => "Записывать, пока кнопка нажата",
        "Photo delay" => "Задержка снимка",
        "2 seconds" => "2 секунды",
        "5 seconds" => "5 секунд",
        "Cancel delayed photo (Ctrl+S)" => "Отменить снимок с задержкой (Ctrl+S)",
        "Default" => "По умолчанию",
        _ => message,
    }
}
