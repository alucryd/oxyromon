use super::*;

#[test]
fn filter_scrolled_list_before_scroll_reset() {
    Owner::new().with(|| {
        let window = ScrollWindow::new();
        window.scroll_top.set(25_000.0 * ROW_HEIGHT);
        window.viewport.set(12.0 * ROW_HEIGHT);
        assert_eq!(window.range(25_123), (24_992, 25_020));
        assert_eq!(window.range(1), (0, 1));
        assert_eq!(window.range(0), (0, 0));
    });
}
