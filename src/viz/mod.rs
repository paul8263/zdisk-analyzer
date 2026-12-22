pub mod palette;
pub mod sunburst;
pub mod treemap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Treemap,
    Sunburst,
}

impl ViewMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Treemap => "方块图",
            ViewMode::Sunburst => "圆环图",
        }
    }
}
