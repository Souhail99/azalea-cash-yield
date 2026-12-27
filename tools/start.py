"""Starts the demo page, and the keeper when this machine holds its key.

    python3 tools/start.py            http://localhost:8000
"""
from __future__ import annotations

import argparse
import functools
import http.server
import shutil
import threading
import webbrowser

import keeper
from stellar_cli import KEEPER, ROOT, address, load_state


class Page(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript"}

    def end_headers(self) -> None:
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, *_) -> None:
        pass  # the terminal is for the keeper


def main() -> None:
    parser = argparse.ArgumentParser(description="Serves the demo page on this machine.")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--no-browser", action="store_true")
    args = parser.parse_args()

    state = load_state()
    if "dca_earn" not in state:
        raise SystemExit("No deployment yet: run python3 tools/deploy.py")
    page = functools.partial(Page, directory=str(ROOT / "web"))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), page)
    url = f"http://localhost:{args.port}"
    print(f"Demo page: {url} (Ctrl+C to stop)")
    if not args.no_browser:
        webbrowser.open(url)

    try:
        if shutil.which("stellar") and address(KEEPER) == state["keeper"]:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            keeper.run(state["dca_earn"])
        else:
            print("Orders are run by the hosted keeper: this machine doesn't hold its key.")
            print("For a contract and a keeper of your own, run python3 tools/deploy.py")
            server.serve_forever()
    except KeyboardInterrupt:
        print("\nStopped.")


if __name__ == "__main__":
    main()
