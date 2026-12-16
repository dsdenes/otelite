macro_rules! api_type {
    (with $($extra:ident),+; $item:item) => {
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize $(, $extra)+)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        $item
    };
    ($item:item) => {
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        $item
    };
}
