/// Supported Tier-1 UI locales.
/// All strings live as static `&'static str` slices in read-only binary `.rdata`
/// (0 bytes heap allocation / 0 bytes idle RAM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
    ZhCn,
    Ja,
    Es,
    De,
    Fr,
    PtBr,
}

impl Locale {
    pub fn parse(code: &str) -> Option<Self> {
        let norm = code.trim().to_ascii_lowercase().replace('_', "-");
        if norm.is_empty() || norm == "auto" {
            return None;
        }
        if norm == "en" || norm.starts_with("en-") {
            return Some(Self::En);
        }
        if norm == "zh" || norm == "zh-cn" || norm.starts_with("zh-hans") || norm == "zh-sg" {
            return Some(Self::ZhCn);
        }
        if norm == "ja" || norm.starts_with("ja-") {
            return Some(Self::Ja);
        }
        if norm == "es" || norm.starts_with("es-") {
            return Some(Self::Es);
        }
        if norm == "de" || norm.starts_with("de-") {
            return Some(Self::De);
        }
        if norm == "fr" || norm.starts_with("fr-") {
            return Some(Self::Fr);
        }
        if norm == "pt" || norm == "pt-br" || norm.starts_with("pt-") {
            return Some(Self::PtBr);
        }
        None
    }

    pub fn resolve(config_value: &str, os_locale: Locale) -> Self {
        Self::parse(config_value).unwrap_or(os_locale)
    }

    pub fn strings(self) -> &'static Strings {
        match self {
            Self::En => &EN,
            Self::ZhCn => &ZH_CN,
            Self::Ja => &JA,
            Self::Es => &ES,
            Self::De => &DE,
            Self::Fr => &FR,
            Self::PtBr => &PT_BR,
        }
    }
}

pub struct Strings {
    // Tray menu
    pub tray_open_deck: &'static str,
    pub tray_pause: &'static str,
    pub tray_resume: &'static str,
    pub tray_pause_5m: &'static str,
    pub tray_autostart: &'static str,
    pub tray_open_config: &'static str,
    pub tray_clear_unpinned: &'static str,
    pub tray_quick_help: &'static str,
    pub tray_about: &'static str,
    pub tray_quit: &'static str,

    // Startup notification
    pub notify_running_title: &'static str,
    pub notify_running_body: &'static str,
    pub notify_autostart_msix_title: &'static str,
    pub notify_autostart_msix_body: &'static str,

    // Paste Deck
    pub deck_all_tab: &'static str,
    pub deck_filter_placeholder: &'static str,
    pub deck_filter_prefix: &'static str,
    pub deck_empty: &'static str,
    pub deck_select_preview: &'static str,
    pub deck_footer: &'static str,

    // Quick Help
    pub help_title: &'static str,
    pub help_hdr_copy: &'static str,
    pub help_copy_cycle: &'static str,
    pub help_copy_commit: &'static str,
    pub help_copy_cancel: &'static str,
    pub help_hdr_deck: &'static str,
    pub help_deck_tabs: &'static str,
    pub help_deck_select: &'static str,
    pub help_deck_filter: &'static str,
    pub help_deck_close: &'static str,
    pub help_hdr_actions: &'static str,
    pub help_act_paste: &'static str,
    pub help_act_plain: &'static str,
    pub help_act_copy: &'static str,
    pub help_act_move: &'static str,
    pub help_act_pin: &'static str,
    pub help_act_del_undo: &'static str,
    pub help_hdr_privacy: &'static str,
    pub help_priv_tray: &'static str,
    pub help_priv_note: &'static str,
    pub help_footer: &'static str,

    // About dialog
    pub about_title: &'static str,
    pub about_tagline: &'static str,
    pub about_publisher: &'static str,
}

static EN: Strings = Strings {
    tray_open_deck: "Open Paste Deck (Ctrl+Shift+V)",
    tray_pause: "Pause Clipboard Capture",
    tray_resume: "Resume Clipboard Capture",
    tray_pause_5m: "Pause for 5 Minutes",
    tray_autostart: "Start with Windows",
    tray_open_config: "Open config.toml",
    tray_clear_unpinned: "Clear Unpinned Items",
    tray_quick_help: "Quick Help (F1)",
    tray_about: "About ClipBucket",
    tray_quit: "Quit ClipBucket",

    notify_running_title: "ClipBucket is running in the system tray",
    notify_running_body: "Copy anything (Ctrl+C) to bucket it, or press Ctrl+Shift+V to open the Paste Deck.",
    notify_autostart_msix_title: "Startup Apps",
    notify_autostart_msix_body: "Toggle ClipBucket in Windows Settings → Apps → Startup.",

    deck_all_tab: "All",
    deck_filter_placeholder: "Type to filter...",
    deck_filter_prefix: "Filter: ",
    deck_empty: "No clips in this bucket yet.",
    deck_select_preview: "Select a clip to preview",
    deck_footer: "Enter/Dbl-Click: Paste | Ctrl+C: Copy | Ctrl+Arrows: Move | Ctrl+Z: Undo | Ctrl+P: Pin | Del: Delete | F1: Full Help",

    help_title: "ClipBucket — Quick Help & Shortcuts",
    help_hdr_copy: "COPY HUD (on Ctrl+C)",
    help_copy_cycle: "Cycle bucket & reset timer",
    help_copy_commit: "Commit to selected bucket",
    help_copy_cancel: "Discard (or General in config)",
    help_hdr_deck: "PASTE DECK (Ctrl+Shift+V)",
    help_deck_tabs: "Switch bucket (keeps filter)",
    help_deck_select: "Select clip & preview",
    help_deck_filter: "Live substring filter",
    help_deck_close: "Close Paste Deck",
    help_hdr_actions: "CLIP ACTIONS",
    help_act_paste: "Paste full multi-format clip",
    help_act_plain: "Paste plain text only",
    help_act_copy: "Copy to clipboard (no paste)",
    help_act_move: "Move clip to adjacent bucket",
    help_act_pin: "Pin / Unpin clip",
    help_act_del_undo: "Delete / Undo delete",
    help_hdr_privacy: "PRIVACY & CONFIG",
    help_priv_tray: "Pause 5m, config.toml, Clear",
    help_priv_note: "100% local & offline — zero telemetry. Password managers & secret patterns (PEM, ghp_, AKIA) are auto-skipped.",
    help_footer: "F1 / Esc / Click: Close Help  |  More docs & config guide: Tray -> About ClipBucket",

    about_title: "About ClipBucket",
    about_tagline: "Ultra-low-footprint bucketed clipboard manager.",
    about_publisher: "Publisher: Nerve and Node",
};

static ZH_CN: Strings = Strings {
    tray_open_deck: "打开粘贴面板 (Ctrl+Shift+V)",
    tray_pause: "暂停剪贴板捕获",
    tray_resume: "恢复剪贴板捕获",
    tray_pause_5m: "暂停 5 分钟",
    tray_autostart: "随 Windows 启动",
    tray_open_config: "打开 config.toml",
    tray_clear_unpinned: "清除未固定项目",
    tray_quick_help: "快速帮助 (F1)",
    tray_about: "关于 ClipBucket",
    tray_quit: "退出 ClipBucket",

    notify_running_title: "ClipBucket 正在系统托盘中运行",
    notify_running_body: "复制内容 (Ctrl+C) 即可分类保存，按 Ctrl+Shift+V 打开粘贴面板。",
    notify_autostart_msix_title: "启动应用",
    notify_autostart_msix_body: "请在 Windows 设置 → 应用 → 启动 中开关 ClipBucket。",

    deck_all_tab: "全部",
    deck_filter_placeholder: "输入以筛选...",
    deck_filter_prefix: "筛选: ",
    deck_empty: "此分组暂无剪贴记录。",
    deck_select_preview: "选择项目以预览",
    deck_footer: "Enter/双击: 粘贴 | Ctrl+C: 复制 | Ctrl+方向键: 移动 | Ctrl+Z: 撤销 | Ctrl+P: 固定 | Del: 删除 | F1: 帮助",

    help_title: "ClipBucket — 快速帮助与快捷键",
    help_hdr_copy: "复制浮条 (Ctrl+C 时)",
    help_copy_cycle: "切换分组并重置倒计时",
    help_copy_commit: "保存到所选分组",
    help_copy_cancel: "取消（或按配置存入默认）",
    help_hdr_deck: "粘贴面板 (Ctrl+Shift+V)",
    help_deck_tabs: "切换分组（保留筛选词）",
    help_deck_select: "选择项目并预览",
    help_deck_filter: "实时子串筛选",
    help_deck_close: "关闭粘贴面板",
    help_hdr_actions: "项目操作",
    help_act_paste: "粘贴完整多格式内容",
    help_act_plain: "仅粘贴纯文本",
    help_act_copy: "仅复制到剪贴板（不粘贴）",
    help_act_move: "移动到相邻分组",
    help_act_pin: "固定 / 取消固定",
    help_act_del_undo: "删除 / 撤销删除",
    help_hdr_privacy: "隐私与配置",
    help_priv_tray: "暂停 5 分钟、配置、清理",
    help_priv_note: "100% 本地离线，零遥测。自动跳过密码管理器及敏感密钥 (PEM, ghp_, AKIA)。",
    help_footer: "F1 / Esc / 点击: 关闭帮助  |  更多文档: 托盘 -> 关于 ClipBucket",

    about_title: "关于 ClipBucket",
    about_tagline: "超低内存占用的分组剪贴板管理器。",
    about_publisher: "发布者: Nerve and Node",
};

static JA: Strings = Strings {
    tray_open_deck: "ペーストデッキを開く (Ctrl+Shift+V)",
    tray_pause: "クリップボード監視を一時停止",
    tray_resume: "クリップボード監視を再開",
    tray_pause_5m: "5 分間一時停止",
    tray_autostart: "Windows 起動時に実行",
    tray_open_config: "config.toml を開く",
    tray_clear_unpinned: "未ピン留め項目を削除",
    tray_quick_help: "クイックヘルプ (F1)",
    tray_about: "ClipBucket について",
    tray_quit: "ClipBucket を終了",

    notify_running_title: "ClipBucket はシステムトレイで実行中です",
    notify_running_body: "コピー (Ctrl+C) で分類保存、Ctrl+Shift+V でデッキを開きます。",
    notify_autostart_msix_title: "スタートアップ アプリ",
    notify_autostart_msix_body: "Windows 設定 → アプリ → スタートアップ で切り替えてください。",

    deck_all_tab: "すべて",
    deck_filter_placeholder: "入力して絞り込み...",
    deck_filter_prefix: "絞り込み: ",
    deck_empty: "このバケットに項目はありません。",
    deck_select_preview: "項目を選択してプレビュー",
    deck_footer: "Enter/ダブルクリック: 貼付 | Ctrl+C: コピー | Ctrl+矢印: 移動 | Ctrl+Z: 元に戻す | Ctrl+P: ピン | Del: 削除 | F1: ヘルプ",

    help_title: "ClipBucket — クイックヘルプ",
    help_hdr_copy: "コピー HUD (Ctrl+C 時)",
    help_copy_cycle: "バケット切替・タイマー延長",
    help_copy_commit: "選択中のバケットへ保存",
    help_copy_cancel: "破棄 (設定により既定へ保存)",
    help_hdr_deck: "ペーストデッキ (Ctrl+Shift+V)",
    help_deck_tabs: "バケット切替 (検索語を保持)",
    help_deck_select: "項目選択・プレビュー",
    help_deck_filter: "リアルタイム絞り込み",
    help_deck_close: "デッキを閉じる",
    help_hdr_actions: "項目操作",
    help_act_paste: "マルチ形式で貼り付け",
    help_act_plain: "プレーンテキストのみ貼り付け",
    help_act_copy: "クリップボードへコピーのみ",
    help_act_move: "隣のバケットへ移動",
    help_act_pin: "ピン留め / 解除",
    help_act_del_undo: "削除 / 削除を取り消す",
    help_hdr_privacy: "プライバシーと設定",
    help_priv_tray: "5分停止, config.toml, 消去",
    help_priv_note: "100% ローカル・オフライン。パスワード管理や秘密鍵 (PEM, ghp_, AKIA) を自動除外。",
    help_footer: "F1 / Esc / クリック: 閉じる  |  詳細: トレイ -> ClipBucket について",

    about_title: "ClipBucket について",
    about_tagline: "超低メモリ・バケット型クリップボードマネージャー。",
    about_publisher: "発行元: Nerve and Node",
};

static ES: Strings = Strings {
    tray_open_deck: "Abrir panel de pegado (Ctrl+Shift+V)",
    tray_pause: "Pausar captura",
    tray_resume: "Reanudar captura",
    tray_pause_5m: "Pausar 5 minutos",
    tray_autostart: "Iniciar con Windows",
    tray_open_config: "Abrir config.toml",
    tray_clear_unpinned: "Borrar elementos no fijados",
    tray_quick_help: "Ayuda rápida (F1)",
    tray_about: "Acerca de ClipBucket",
    tray_quit: "Salir de ClipBucket",

    notify_running_title: "ClipBucket se ejecuta en la bandeja del sistema",
    notify_running_body: "Copia algo (Ctrl+C) para guardarlo o pulsa Ctrl+Shift+V para abrir el panel.",
    notify_autostart_msix_title: "Aplicaciones de inicio",
    notify_autostart_msix_body: "Activa ClipBucket en Configuración → Aplicaciones → Inicio.",

    deck_all_tab: "Todo",
    deck_filter_placeholder: "Escribe para filtrar...",
    deck_filter_prefix: "Filtro: ",
    deck_empty: "Aún no hay recortes aquí.",
    deck_select_preview: "Selecciona un recorte",
    deck_footer: "Enter/Doble clic: Pegar | Ctrl+C: Copiar | Ctrl+Flechas: Mover | Ctrl+Z: Deshacer | Ctrl+P: Fijar | Supr: Borrar | F1: Ayuda",

    help_title: "ClipBucket — Ayuda rápida y atajos",
    help_hdr_copy: "HUD DE COPIA (al pulsar Ctrl+C)",
    help_copy_cycle: "Cambiar grupo y reiniciar",
    help_copy_commit: "Guardar en grupo elegido",
    help_copy_cancel: "Descartar (o General)",
    help_hdr_deck: "PANEL DE PEGADO (Ctrl+Shift+V)",
    help_deck_tabs: "Cambiar grupo (mantiene filtro)",
    help_deck_select: "Seleccionar y previsualizar",
    help_deck_filter: "Filtro en vivo",
    help_deck_close: "Cerrar panel",
    help_hdr_actions: "ACCIONES",
    help_act_paste: "Pegar formato completo",
    help_act_plain: "Pegar solo texto plano",
    help_act_copy: "Copiar al portapapeles",
    help_act_move: "Mover a grupo adyacente",
    help_act_pin: "Fijar / Desfijar",
    help_act_del_undo: "Eliminar / Deshacer",
    help_hdr_privacy: "PRIVACIDAD Y CONFIG",
    help_priv_tray: "Pausa 5m, config.toml, Limpiar",
    help_priv_note: "100% local y sin telemetría. Omite gestores de contraseñas y claves (PEM, ghp_, AKIA).",
    help_footer: "F1 / Esc / Clic: Cerrar  |  Más info: Bandeja -> Acerca de ClipBucket",

    about_title: "Acerca de ClipBucket",
    about_tagline: "Gestor de portapapeles por grupos de ultrabajo consumo.",
    about_publisher: "Editor: Nerve and Node",
};

static DE: Strings = Strings {
    tray_open_deck: "Ablage-Deck öffnen (Ctrl+Shift+V)",
    tray_pause: "Erfassung pausieren",
    tray_resume: "Erfassung fortsetzen",
    tray_pause_5m: "Für 5 Minuten pausieren",
    tray_autostart: "Mit Windows starten",
    tray_open_config: "config.toml öffnen",
    tray_clear_unpinned: "Unfixierte Einträge löschen",
    tray_quick_help: "Kurzhilfe (F1)",
    tray_about: "Über ClipBucket",
    tray_quit: "ClipBucket beenden",

    notify_running_title: "ClipBucket läuft im Infobereich",
    notify_running_body: "Kopieren (Ctrl+C) zum Einsortieren oder Ctrl+Shift+V für das Ablage-Deck.",
    notify_autostart_msix_title: "Autostart-Apps",
    notify_autostart_msix_body: "ClipBucket in Windows-Einstellungen → Apps → Autostart umschalten.",

    deck_all_tab: "Alle",
    deck_filter_placeholder: "Tippen zum Filtern...",
    deck_filter_prefix: "Filter: ",
    deck_empty: "Noch keine Einträge hier.",
    deck_select_preview: "Eintrag für Vorschau wählen",
    deck_footer: "Enter/Doppelklick: Einfügen | Ctrl+C: Kopieren | Ctrl+Pfeile: Verschieben | Ctrl+Z: Rückgängig | Ctrl+P: Fixieren | Entf: Löschen | F1: Hilfe",

    help_title: "ClipBucket — Kurzhilfe & Tastenkürzel",
    help_hdr_copy: "KOPIER-HUD (bei Ctrl+C)",
    help_copy_cycle: "Gruppe wechseln & Timer neu",
    help_copy_commit: "In gewählter Gruppe speichern",
    help_copy_cancel: "Verwerfen (oder Allgemein)",
    help_hdr_deck: "ABLAGE-DECK (Ctrl+Shift+V)",
    help_deck_tabs: "Gruppe wechseln (Filter bleibt)",
    help_deck_select: "Wählen & Vorschau zeigen",
    help_deck_filter: "Live-Textfilter",
    help_deck_close: "Deck schließen",
    help_hdr_actions: "AKTIONEN",
    help_act_paste: "Mit allen Formaten einfügen",
    help_act_plain: "Nur als Klartext einfügen",
    help_act_copy: "Nur in Zwischenablage",
    help_act_move: "In Nachbargruppe bewegen",
    help_act_pin: "Fixieren / Lösen",
    help_act_del_undo: "Löschen / Rückgängig",
    help_hdr_privacy: "DATENSCHUTZ & KONFIG",
    help_priv_tray: "5m Pause, config.toml, Leeren",
    help_priv_note: "100% lokal & offline, keine Telemetrie. Passwortmanager & Keys (PEM, ghp_, AKIA) werden übersprungen.",
    help_footer: "F1 / Esc / Klick: Schließen  |  Doku: Infobereich -> Über ClipBucket",

    about_title: "Über ClipBucket",
    about_tagline: "Extrem ressourcensparender Gruppen-Zwischenablage-Manager.",
    about_publisher: "Herausgeber: Nerve and Node",
};

static FR: Strings = Strings {
    tray_open_deck: "Ouvrir le panneau (Ctrl+Shift+V)",
    tray_pause: "Mettre en pause la capture",
    tray_resume: "Reprendre la capture",
    tray_pause_5m: "Pause pendant 5 minutes",
    tray_autostart: "Lancer avec Windows",
    tray_open_config: "Ouvrir config.toml",
    tray_clear_unpinned: "Effacer les éléments non épinglés",
    tray_quick_help: "Aide rapide (F1)",
    tray_about: "À propos de ClipBucket",
    tray_quit: "Quitter ClipBucket",

    notify_running_title: "ClipBucket fonctionne dans la zone de notification",
    notify_running_body: "Copiez (Ctrl+C) pour classer ou appuyez sur Ctrl+Shift+V pour ouvrir le panneau.",
    notify_autostart_msix_title: "Applications au démarrage",
    notify_autostart_msix_body: "Activez ClipBucket dans Paramètres → Applications → Démarrage.",

    deck_all_tab: "Tout",
    deck_filter_placeholder: "Tapez pour filtrer...",
    deck_filter_prefix: "Filtre : ",
    deck_empty: "Aucun élément dans ce groupe.",
    deck_select_preview: "Sélectionnez pour prévisualiser",
    deck_footer: "Entrée/Dbl-clic: Coller | Ctrl+C: Copier | Ctrl+Flèches: Déplacer | Ctrl+Z: Annuler | Ctrl+P: Épingler | Suppr: Effacer | F1: Aide",

    help_title: "ClipBucket — Aide rapide & raccourcis",
    help_hdr_copy: "HUD DE COPIE (Ctrl+C)",
    help_copy_cycle: "Changer de groupe & délai",
    help_copy_commit: "Enregistrer dans le groupe",
    help_copy_cancel: "Annuler (ou Général)",
    help_hdr_deck: "PANNEAU (Ctrl+Shift+V)",
    help_deck_tabs: "Changer groupe (garde filtre)",
    help_deck_select: "Sélectionner & aperçu",
    help_deck_filter: "Filtre instantané",
    help_deck_close: "Fermer le panneau",
    help_hdr_actions: "ACTIONS",
    help_act_paste: "Coller format complet",
    help_act_plain: "Coller texte brut seul",
    help_act_copy: "Copier sans coller",
    help_act_move: "Déplacer vers groupe voisin",
    help_act_pin: "Épingler / Détacher",
    help_act_del_undo: "Supprimer / Annuler",
    help_hdr_privacy: "CONFIDENTIALITÉ",
    help_priv_tray: "Pause 5m, config.toml, Vider",
    help_priv_note: "100% local, hors ligne, zéro télémétrie. Gestionnaires et clés (PEM, ghp_, AKIA) ignorés.",
    help_footer: "F1 / Esc / Clic : Fermer  |  Plus d'infos : Zone de notif -> À propos",

    about_title: "À propos de ClipBucket",
    about_tagline: "Gestionnaire de presse-papiers par groupes ultra-léger.",
    about_publisher: "Éditeur : Nerve and Node",
};

static PT_BR: Strings = Strings {
    tray_open_deck: "Abrir painel de colagem (Ctrl+Shift+V)",
    tray_pause: "Pausar captura",
    tray_resume: "Retomar captura",
    tray_pause_5m: "Pausar por 5 minutos",
    tray_autostart: "Iniciar com o Windows",
    tray_open_config: "Abrir config.toml",
    tray_clear_unpinned: "Limpar itens não fixados",
    tray_quick_help: "Ajuda rápida (F1)",
    tray_about: "Sobre o ClipBucket",
    tray_quit: "Sair do ClipBucket",

    notify_running_title: "ClipBucket está rodando na bandeja do sistema",
    notify_running_body: "Copie algo (Ctrl+C) para organizar ou pressione Ctrl+Shift+V para abrir o painel.",
    notify_autostart_msix_title: "Aplicativos de inicialização",
    notify_autostart_msix_body: "Ative o ClipBucket em Configurações → Aplicativos → Inicialização.",

    deck_all_tab: "Todos",
    deck_filter_placeholder: "Digite para filtrar...",
    deck_filter_prefix: "Filtro: ",
    deck_empty: "Nenhum item neste grupo ainda.",
    deck_select_preview: "Selecione um item para visualizar",
    deck_footer: "Enter/Duplo clique: Colar | Ctrl+C: Copiar | Ctrl+Setas: Mover | Ctrl+Z: Desfazer | Ctrl+P: Fixar | Del: Apagar | F1: Ajuda",

    help_title: "ClipBucket — Ajuda rápida e atalhos",
    help_hdr_copy: "HUD DE CÓPIA (ao copiar)",
    help_copy_cycle: "Trocar grupo e tempo",
    help_copy_commit: "Salvar no grupo escolhido",
    help_copy_cancel: "Descartar (ou Geral)",
    help_hdr_deck: "PAINEL (Ctrl+Shift+V)",
    help_deck_tabs: "Trocar grupo (mantém filtro)",
    help_deck_select: "Selecionar e visualizar",
    help_deck_filter: "Filtro instantâneo",
    help_deck_close: "Fechar painel",
    help_hdr_actions: "AÇÕES",
    help_act_paste: "Colar formato completo",
    help_act_plain: "Colar apenas texto puro",
    help_act_copy: "Copiar sem colar",
    help_act_move: "Mover para grupo vizinho",
    help_act_pin: "Fixar / Desafixar",
    help_act_del_undo: "Apagar / Desfazer",
    help_hdr_privacy: "PRIVACIDADE E CONFIG",
    help_priv_tray: "Pausa 5m, config.toml, Limpar",
    help_priv_note: "100% local e offline, zero telemetria. Cofres de senhas e chaves (PEM, ghp_, AKIA) ignorados.",
    help_footer: "F1 / Esc / Clique: Fechar  |  Mais docs: Bandeja -> Sobre o ClipBucket",

    about_title: "Sobre o ClipBucket",
    about_tagline: "Gerenciador de área de transferência por grupos ultraleve.",
    about_publisher: "Publicador: Nerve and Node",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tier1_locales_and_falls_back() {
        assert_eq!(Locale::parse("en-US"), Some(Locale::En));
        assert_eq!(Locale::parse("zh_CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::parse("zh-Hans-CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::parse("ja-JP"), Some(Locale::Ja));
        assert_eq!(Locale::parse("es-MX"), Some(Locale::Es));
        assert_eq!(Locale::parse("de-DE"), Some(Locale::De));
        assert_eq!(Locale::parse("fr-FR"), Some(Locale::Fr));
        assert_eq!(Locale::parse("pt_BR"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("auto"), None);
        assert_eq!(Locale::resolve("unknown", Locale::Ja), Locale::Ja);
        assert!(!Locale::ZhCn.strings().tray_quit.is_empty());
    }
}
