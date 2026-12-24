pub mod palette;
pub mod sunburst;
pub mod treemap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Treemap,
    Sunburst,
    LargeFiles,
    Duplicates,
}

impl ViewMode {
    pub fn is_chart(self) -> bool {
        matches!(self, ViewMode::Treemap | ViewMode::Sunburst)
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Treemap => crate::i18n::tr("方块图", "Treemap"),
            ViewMode::Sunburst => crate::i18n::tr("圆环图", "Sunburst"),
            ViewMode::LargeFiles => crate::i18n::tr("大文件", "Large Files"),
            ViewMode::Duplicates => crate::i18n::tr("重复文件", "Duplicates"),
        }
    }
}
