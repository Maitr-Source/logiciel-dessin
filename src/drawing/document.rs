//! Données CPU d'un projet AGD.

/// Bit haut réservé dans `AgdLayer::blend_mode` pour l'écrêtage en mémoire.
/// Il n'est jamais sérialisé tel quel : la v2 écrit un octet `clipping` séparé.
pub const AGD_CLIPPING_FLAG: u32 = 1 << 31;

#[derive(Debug, Clone, PartialEq)]
pub struct AgdLayer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    /// 0..=12 pour le mode, avec `AGD_CLIPPING_FLAG` en bit haut pour
    /// l'écrêtage en mémoire. Voir [`Self::blend_mode_id`] / [`Self::clipping`].
    pub blend_mode: u32,
    pub pixels: Vec<u8>, // RGBA8 décompressé
    /// Masque 8 bits (1 octet par pixel, 255 = opaque). `None` = pas de masque.
    pub mask: Option<Vec<u8>>,
}

impl Default for AgdLayer {
    fn default() -> Self {
        Self {
            name: String::new(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: Vec::new(),
            mask: None,
        }
    }
}

impl AgdLayer {
    #[inline]
    pub fn with_mask(mut self, mask: Vec<u8>) -> Self {
        self.mask = Some(mask);
        self
    }

    /// Identifiant de fusion 0..=12, sans le drapeau d'écrêtage.
    #[inline]
    pub fn blend_mode_id(&self) -> u32 {
        self.blend_mode & !AGD_CLIPPING_FLAG
    }

    #[inline]
    pub fn clipping(&self) -> bool {
        self.blend_mode & AGD_CLIPPING_FLAG != 0
    }

    #[inline]
    pub fn set_clipping(&mut self, clipping: bool) {
        if clipping {
            self.blend_mode |= AGD_CLIPPING_FLAG;
        } else {
            self.blend_mode &= !AGD_CLIPPING_FLAG;
        }
    }

    #[inline]
    pub fn with_clipping(mut self, clipping: bool) -> Self {
        self.set_clipping(clipping);
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgdProject {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<AgdLayer>,
}
