document.querySelector("button").addEventListener("click", async () => {
    await navigator.clipboard.writeText("fixture-\u03c0");
    if (window !== window.top) {
        await browser.runtime.sendMessage("choose-login");
        return;
    }
    document.body.style.height = "240px";
    document.title = "Expanded";
});
if (window === window.top) {
    window.addEventListener("resize", () => {
        if (innerWidth === 240 && innerHeight === 128)
            document.title = "Popup resized";
    });
}
