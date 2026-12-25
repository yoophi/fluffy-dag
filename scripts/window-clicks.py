"""Linux WebDriver round trip through the actual Tauri editor and YAML store."""
import json
import os
import shutil
import subprocess
import tempfile
import urllib.request
from pathlib import Path

from selenium.common.exceptions import StaleElementReferenceException
from selenium import webdriver
from selenium.webdriver import ActionChains
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys
from selenium.webdriver.common.options import ArgOptions
from selenium.webdriver.support.ui import Select, WebDriverWait


def exercise_window(driver, path):
    wait = WebDriverWait(driver, 20, ignored_exceptions=(StaleElementReferenceException,))
    nodes = ".react-flow__node"
    analyze = nodes + '[data-id="analyze"]'
    design = nodes + '[data-id="design"]'

    def by_text(tag, text):
        return driver.find_element(By.XPATH, f"//{tag}[normalize-space(.)='{text}']")

    def selection():
        return {node.get_attribute("data-id")
                for node in driver.find_elements(By.CSS_SELECTOR, nodes + ".selected")}

    def canvas():
        return driver.execute_script("""
            return {
                nodes: [...document.querySelectorAll('.react-flow__node')].map(n =>
                    [n.dataset.id, n.innerText, n.style.transform, n.style.width, n.style.height, n.querySelector('.task-node')?.style.backgroundColor,
                     n.querySelector('[data-status]')?.dataset.status]),
                edges: [...document.querySelectorAll('.react-flow__edge')].map(e => e.dataset.id),
            };
        """)

    first = wait.until(lambda d: d.find_element(By.CSS_SELECTOR, analyze))
    wait.until(lambda d: len(d.find_elements(By.CSS_SELECTOR, ".react-flow__edge")) == 6)
    # Start on empty canvas and drag over just the first two adjacent steps.
    left, top, right, bottom = driver.execute_script("""
        const a = arguments[0].getBoundingClientRect(), b = arguments[1].getBoundingClientRect();
        const start = [Math.round(a.left - 18), Math.round(a.top - 24)];
        const target = document.elementFromPoint(...start);
        if (!target?.classList.contains('react-flow__pane'))
            throw new Error('Drag start is obscured by ' + target?.outerHTML.slice(0, 240));
        return [...start, Math.round(b.left + b.width / 2), Math.round(b.top + b.height / 2)];
    """, first, driver.find_element(By.CSS_SELECTOR, design))
    pointer = ActionChains(driver)
    pointer.w3c_actions.pointer_action.move_to_location(left, top)
    pointer.w3c_actions.pointer_action.pointer_down()
    pointer.perform()
    # Send distinct moves so WebKit delivers a drag between pressing and releasing.
    pointer.w3c_actions.pointer_action.move_to_location(left + 10, top + 10)
    pointer.perform()
    pointer.w3c_actions.pointer_action.move_to_location(right, bottom)
    pointer.perform()
    wait.until(lambda _: selection() == {"analyze", "design"})
    pointer.w3c_actions.pointer_action.pointer_up()
    pointer.perform()
    assert selection() == {"analyze", "design"}
    # Clear the group before opening one node's menu.
    ActionChains(driver).send_keys(Keys.ESCAPE).perform()
    wait.until(lambda d: not d.find_elements(By.CSS_SELECTOR, nodes + ".selected"))
    ActionChains(driver).context_click(first).perform()
    wait.until(lambda d: by_text("button[@role='menuitemradio']", "완료")).click()
    wait.until(lambda d: d.find_element(By.CSS_SELECTOR, analyze + ' [data-status="done"]'))

    first.click()
    separator = driver.find_element(By.CSS_SELECTOR, '[role="separator"]')
    before = separator.get_attribute("aria-valuenow")
    position = first.value_of_css_property("transform")
    driver.execute_script("arguments[0].focus()", separator)
    ActionChains(driver).send_keys(Keys.ARROW_LEFT).perform()
    wait.until(lambda _: separator.get_attribute("aria-valuenow") != before)
    assert first.value_of_css_property("transform") == position
    ActionChains(driver).send_keys(Keys.ARROW_RIGHT).perform()
    by_text("button[@role='tab']", "인스펙터").click()
    width = driver.find_element(By.XPATH, "//label[normalize-space(.)='너비']/input")
    # WebKitGTK WebDriver does not reliably type digits into native spinbuttons.
    # Commit through the same focus/blur path as a user editing the inspector.
    driver.execute_script("""
        const width = arguments[0];
        width.focus();
        width.valueAsNumber = 235;
        width.dispatchEvent(new Event('input', { bubbles: true }));
        width.blur();
    """, width)
    wait.until(lambda _: driver.execute_script("return arguments[0].style.width", first) == "235px")
    picker = driver.find_element(By.XPATH, "//label[normalize-space(.)='배경색']/input")
    ActionChains(driver).move_to_element(picker).perform()
    driver.execute_script("""
        const picker = arguments[0];
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(picker, '#32a456');
        picker.dispatchEvent(new Event('change', { bubbles: true }));
    """, picker)
    wait.until(lambda _: driver.execute_script(
        "return arguments[0].querySelector('.task-node').style.backgroundColor", first) == "rgb(50, 164, 86)")
    ActionChains(driver).send_keys(Keys.ESCAPE).perform()
    before = canvas()
    assert {n[0] for n in before["nodes"]} == {"delivery", "analyze", "design", "implement", "test", "verify", "report"} and len(set(before["edges"])) == 6

    by_text("button", "저장").click()
    # saved: the header names the file and its save state has nothing left to say
    def saved_as_path(d):
        return (d.find_element(By.CSS_SELECTOR, ".editor-file").text == path.name
                and d.find_element(By.CSS_SELECTOR, ".editor-identity [role=status]").text == "")
    wait.until(saved_as_path)
    saved = path.read_bytes()
    assert b"version: 2" in saved and b"status: done" in saved and b"#32a456" in saved

    Select(driver.find_element(By.CSS_SELECTOR, 'select[aria-label="템플릿에서 새로 만들기"]')).select_by_visible_text("빈 문서")
    wait.until(lambda d: not d.find_elements(By.CSS_SELECTOR, nodes))
    by_text("button", "열기").click()
    wait.until(lambda d: saved_as_path(d) and canvas() == before)
    # Re-serialize the reloaded document to check fields that aren't painted on the canvas.
    path.unlink()
    by_text("button", "저장").click()
    wait.until(lambda _: path.is_file() and path.read_bytes() == saved)
    # A canvas overlay used to intercept this pointer click, even when the button was visible.
    by_text("button", "반복 추가").click()
    wait.until(lambda _: by_text("button", "편집")).click()
    back = wait.until(lambda _: by_text("button", "돌아가기"))
    by_text("button", "작업 추가").click()
    back.click()
    wait.until(lambda d: not d.find_elements(By.CSS_SELECTOR, ".editor-inside"))
    print("Window clicks passed: context menu, drag selection, and YAML save/open round trip.")


def exercise_run(driver, url):
    wait = WebDriverWait(driver, 20, ignored_exceptions=(StaleElementReferenceException,))

    def call(tool, **arguments):
        message = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": arguments}}
        request = urllib.request.Request(url, json.dumps(message).encode(),
                                         {"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=5) as response:
            result = json.load(response)["result"]
        assert not result["isError"], result

    call("set_dag", nodes=[
        {"id": "build", "title": "Build", "x": 0, "y": 28},
        {"id": "check", "kind": "condition", "title": "Passed?", "x": 240, "y": 0},
        {"id": "ship", "title": "Ship", "x": 480, "y": 28},
    ], edges=[
        {"source": "build", "target": "check"},
        {"source": "check", "target": "ship", "branch": "then"},
        {"source": "check", "target": "build", "branch": "else", "back": True, "maxLoops": 3},
    ])
    wait.until(lambda d: {n.get_attribute("data-id") for n in d.find_elements(By.CSS_SELECTOR, ".react-flow__node")} == {"build", "check", "ship"})
    def fit():
        return driver.find_element(By.CSS_SELECTOR, 'button[aria-label="화면 맞춤 유지"]')

    wait.until(lambda _: fit().get_attribute("aria-pressed") == "true")
    fit().click()
    wait.until(lambda _: fit().get_attribute("aria-pressed") == "false")
    call("update_node", id="ship", title="Ship release")
    wait.until(lambda _: fit().get_attribute("aria-pressed") == "true")
    def toggle():
        return driver.find_element(By.XPATH, '//button[normalize-space(.)="실행 보기"]')

    toggle().click()
    wait.until(lambda _: toggle().get_attribute("aria-pressed") == "true")
    call("report_run", node="build", reason="Compiler failed")
    call("report_run", node="check", branch="else", iteration=2)
    failed = '.react-flow__node[data-id="build"] .node-failure'
    selected = '.run-edge-label[data-taken="true"]'
    # WebKitDriver drops text from ellipsized badges with overflow:hidden.
    # Check the rendered badge and read the full reason through the inspector.
    def visible_reason(d):
        badge = d.find_element(By.CSS_SELECTOR, failed)
        return d.execute_script("""
            const badge = arguments[0], box = badge.getBoundingClientRect();
            return box.width > 0 && box.height > 0 && getComputedStyle(badge).visibility === 'visible'
                && badge.innerText.includes('Compiler failed') && badge.title === 'Compiler failed';
        """, badge)

    wait.until(visible_reason)
    driver.find_element(By.CSS_SELECTOR, '.react-flow__node[data-id="build"]').click()
    wait.until(lambda d: "Compiler failed" in d.find_element(By.CSS_SELECTOR, ".run-failure-reason").text)
    wait.until(lambda d: "2회차" in d.find_element(By.CSS_SELECTOR, selected).text)
    assert len(driver.find_elements(By.CSS_SELECTOR, selected)) == 1
    assert not driver.find_element(By.XPATH, '//button[normalize-space(.)="작업 추가"]').is_enabled()
    call("set_run_mode", active=False)
    wait.until(lambda d: not d.find_elements(By.CSS_SELECTOR, failed + ", " + selected))
    wait.until(lambda d: d.find_element(By.XPATH, '//button[normalize-space(.)="작업 추가"]').is_enabled())
    print("Window displayed the failure reason, selected loop and iteration during the run.")


def driver_ready(_):
    try:
        with urllib.request.urlopen("http://127.0.0.1:4444/status", timeout=1) as response:
            return json.load(response)["value"]["ready"]
    except (OSError, ValueError, KeyError):
        return False


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "round-trip.dag.yaml"
        env = dict(os.environ, FLUFFY_DAG_E2E_DOCUMENT=str(path), FLUFFY_DAG_MCP_ADDR="127.0.0.1:17438",
                   FLUFFY_DATA_DIR=str(Path(folder) / "drafts"))
        with subprocess.Popen(["tauri-driver"], env=env) as server:
            try:
                WebDriverWait(server, 10).until(driver_ready)
                options = ArgOptions()
                options.set_capability("tauri:options", {"application": str(Path("target/debug/fluffy-dag").resolve())})
                with webdriver.Remote(command_executor="http://127.0.0.1:4444", options=options) as driver:
                    exercise_window(driver, path)
                # Run reports use their own document. A pending local edit from the
                # sub-DAG scenario can otherwise be merged into the MCP fixture.
                # Its draft would open the recovery dialog over the canvas.
                shutil.rmtree(Path(folder) / "drafts", ignore_errors=True)
                with webdriver.Remote(command_executor="http://127.0.0.1:4444", options=options) as driver:
                    WebDriverWait(driver, 20).until(
                        lambda d: d.find_element(By.CSS_SELECTOR, '.react-flow__node[data-id="analyze"]')
                    )
                    try:
                        exercise_run(driver, "http://127.0.0.1:17438/mcp")
                    except Exception:
                        print("Run view at failure:", driver.execute_script("""
                            return {text: document.body.innerText,
                                nodes: [...document.querySelectorAll('.react-flow__node')].map(n =>
                                  [n.dataset.id, getComputedStyle(n).visibility, n.textContent])};
                        """), flush=True)
                        raise
            finally:
                server.terminate()
