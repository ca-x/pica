use super::Page;
pub const PAGE: Page = Page {
    id: "magpie",
    title: "Magpie",
    address: "远程地址，含端口或路径前缀",
    protocol: "magpie",
    url: "",
    model: "",
    form: super::Form {
        fields: &[super::Field::Mcp, super::Field::Library],
        submit: "source.connect",
        sync: true,
    },
};
