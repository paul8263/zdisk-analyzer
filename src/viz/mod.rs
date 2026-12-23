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
            ViewMode::Treemap => "方块图",
            ViewMode::Sunburst => "圆环图",
            ViewMode::LargeFiles => "大文件",
            ViewMode::Duplicates => "重复文件",
        }
    }
}
