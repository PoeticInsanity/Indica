// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::Stage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Fr,
    Es,
    De,
    It,
    Pt,
    Ru,
    Pl,
    ZhCn,
}

impl Language {
    pub fn from_tag(tag: &str) -> Self {
        let main = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        match main.as_str() {
            "fr" => Language::Fr,
            "es" => Language::Es,
            "de" => Language::De,
            "it" => Language::It,
            "pt" => Language::Pt,
            "ru" => Language::Ru,
            "pl" if crate::presentation::window::extended_languages() => Language::Pl,
            "zh" if crate::presentation::window::simplified_chinese(tag)
                && crate::overlay::menu::chinese_available() =>
            {
                Language::ZhCn
            }
            _ => Language::En,
        }
    }

    pub fn user() -> Self {
        let launcher = || {
            std::env::var("COROQ_LANGUAGE").ok().filter(|s| {
                let s = s.trim();
                !s.is_empty() && !s.eq_ignore_ascii_case("auto") && !s.eq_ignore_ascii_case("system")
            })
        };
        let tag = crate::presentation::window::language().or_else(launcher);
        Self::from_tag(tag.as_deref().unwrap_or("en"))
    }

    pub fn stage(self, stage: Stage) -> &'static str {
        use Language::*;
        match (stage, self) {
            (Stage::Starting, En) => "Starting the game",
            (Stage::Starting, Fr) => "Démarrage du jeu",
            (Stage::Starting, Es) => "Iniciando el juego",
            (Stage::Starting, De) => "Spiel wird gestartet",
            (Stage::Starting, It) => "Avvio del gioco",
            (Stage::Starting, Pt) => "Iniciando o jogo",
            (Stage::Starting, ZhCn) => "正在启动游戏",
            (Stage::Starting, Pl) => "Uruchamianie gry",
            (Stage::Starting, Ru) => "Запуск игры",
            (Stage::Shaders, En) => "Preparing shaders",
            (Stage::Shaders, Fr) => "Préparation des shaders",
            (Stage::Shaders, Es) => "Preparando shaders",
            (Stage::Shaders, De) => "Shader werden vorbereitet",
            (Stage::Shaders, It) => "Preparazione degli shader",
            (Stage::Shaders, Pt) => "Preparando shaders",
            (Stage::Shaders, ZhCn) => "正在准备着色器",
            (Stage::Shaders, Pl) => "Przygotowywanie shaderów",
            (Stage::Shaders, Ru) => "Подготовка шейдеров",
            (Stage::Loading, En) => "Loading the game",
            (Stage::Loading, Fr) => "Chargement du jeu",
            (Stage::Loading, Es) => "Cargando el juego",
            (Stage::Loading, De) => "Spiel wird geladen",
            (Stage::Loading, It) => "Caricamento del gioco",
            (Stage::Loading, Pt) => "Carregando o jogo",
            (Stage::Loading, ZhCn) => "正在加载游戏",
            (Stage::Loading, Pl) => "Wczytywanie gry",
            (Stage::Loading, Ru) => "Загрузка игры",
            (Stage::DriverCache, En) => "Opening the driver’s shader cache",
            (Stage::DriverCache, Fr) => "Ouverture du cache de shaders du pilote",
            (Stage::DriverCache, Es) => "Abriendo la caché de shaders del controlador",
            (Stage::DriverCache, De) => "Shader-Cache des Treibers wird geöffnet",
            (Stage::DriverCache, It) => "Apertura della cache shader del driver",
            (Stage::DriverCache, Pt) => "Abrindo o cache de shaders do driver",
            (Stage::DriverCache, ZhCn) => "正在打开驱动程序的着色器缓存",
            (Stage::DriverCache, Pl) => "Otwieranie pamięci podręcznej shaderów sterownika",
            (Stage::DriverCache, Ru) => "Открытие кэша шейдеров драйвера",
        }
    }

    fn grouped(n: u64) -> String {
        let digits = n.to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    }

    pub fn pipelines(self, ready: u64, total: u64) -> String {
        let (r, t) = (Self::grouped(ready), Self::grouped(total));
        use Language::*;
        match self {
            En => format!("{r} of {t} pipelines ready"),
            Fr => format!("{r} sur {t} pipelines prêts"),
            Es => format!("{r} de {t} pipelines listos"),
            De => format!("{r} von {t} Pipelines bereit"),
            It => format!("{r} di {t} pipeline pronti"),
            Pt => format!("{r} de {t} pipelines prontos"),
            Ru => format!("готово {r} из {t} конвейеров"),
            Pl => format!("{r} z {t} potoków gotowych"),
            ZhCn => format!("{r}/{t} 个管线已就绪"),
        }
    }

    pub fn pressure(self, slots: usize, ceiling: usize) -> String {
        use Language::*;
        match self {
            En => format!("Low on memory, {slots} of {ceiling} workers"),
            Fr => format!("Mémoire faible, {slots} workers sur {ceiling}"),
            Es => format!("Memoria baja, {slots} de {ceiling} workers"),
            De => format!("Wenig Speicher, {slots} von {ceiling} Workern"),
            It => format!("Memoria bassa, {slots} worker su {ceiling}"),
            Pt => format!("Memória baixa, {slots} de {ceiling} workers"),
            Ru => format!("Мало памяти, {slots} из {ceiling} обработчиков"),
            Pl => format!("Mało pamięci, {slots} z {ceiling} procesów roboczych"),
            ZhCn => format!("内存不足，{slots}/{ceiling} 个工作线程"),
        }
    }

    pub fn left(self, d: Duration) -> String {
        let s = d.as_secs();
        let under_minute = s < 60;
        let (n, unit_s) = if under_minute { (s.div_ceil(5).max(1) * 5, true) } else { (s.div_ceil(60), false) };
        match (self, unit_s) {
            (Language::ZhCn, true) => format!("还需约 {n} 秒"),
            (Language::ZhCn, false) => format!("还需约 {n} 分钟"),
            (Language::Pl, true) => format!("pozostało ok. {n} s"),
            (Language::Pl, false) => format!("pozostało ok. {n} min"),
            (Language::En, true) => format!("about {n} s left"),
            (Language::En, false) => format!("about {n} min left"),
            (Language::Fr, true) => format!("environ {n} s restantes"),
            (Language::Fr, false) => format!("environ {n} min restantes"),
            (Language::Es, true) => format!("quedan unos {n} s"),
            (Language::Es, false) => format!("quedan unos {n} min"),
            (Language::De, true) => format!("noch etwa {n} s"),
            (Language::De, false) => format!("noch etwa {n} min"),
            (Language::It, true) => format!("circa {n} s rimanenti"),
            (Language::It, false) => format!("circa {n} min rimanenti"),
            (Language::Pt, true) => format!("faltam cerca de {n} s"),
            (Language::Pt, false) => format!("faltam cerca de {n} min"),
            (Language::Ru, true) => format!("осталось около {n} с"),
            (Language::Ru, false) => format!("осталось около {n} мин"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drivers_cache_has_its_words_in_every_language() {
        use Language::*;
        let mut words = Vec::new();
        for language in [En, Fr, Es, De, It, Pt, Ru, Pl, ZhCn] {
            let said = language.stage(Stage::DriverCache);
            assert_ne!(said, language.stage(Stage::Loading), "{language:?}");
            words.push(said);
        }
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), 9);
    }
}
