# /// script
# requires-python = ">=3.11"
# dependencies = ["pyte>=0.8.2,<0.9"]
# ///
"""Exercise re-login through a real PTY. Pass --browser to also open a local login page."""
import hashlib
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.dont_write_bytecode = True
from settings_tabs import App, find, find_on_row


class LoginEndpoint(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == '/browser-login':
            self.send_response(200)
            self.send_header('Cache-Control', 'no-store')
            self.send_header('Set-Cookie', 'session=fresh; Path=/; HttpOnly')
            self.end_headers()
            self.wfile.write(b'<title>Local re-login fixture</title>')
            browser_opened.set()
            return
        if self.path != '/login':
            self.send_error(404)
            return
        if len(requests) == 0:
            response = b'failed'
        else:
            response = b'new'
        requests.append(self.headers.get('Cookie'))
        if len(requests) == 2:
            release.wait(10)
        self.send_response(200)
        self.end_headers()
        self.wfile.write(response)

    def log_message(self, *_):
        pass


def wait_for(app, text):
    deadline = time.monotonic() + 6
    while text not in app.text() and time.monotonic() < deadline:
        app.pump(.2)
    assert text in app.text(), app.text()


requests = []
release = threading.Event()
browser_opened = threading.Event()
server = ThreadingHTTPServer(('127.0.0.1', 0), LoginEndpoint)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f'http://127.0.0.1:{server.server_port}'
state_name = hashlib.md5(base.encode()).hexdigest() + '.json'
browser_state_name = hashlib.md5((base + '/browser').encode()).hexdigest() + '.json'
old_state = dict(kv={'keep': 'value'}, variable='custom', cookies={'127.0.0.1': 'old=1'},
                 login_header={'X-Old-Token': 'stale'})


def seed(home):
    data = home / '.trnovel/data'
    (data / 'source-state').mkdir(parents=True)
    login_script = """function login() {
        const token = net.ajax(SOURCE_URL + '/login');
        if (token !== 'new') throw Error('fixture rejected');
        source.putLoginHeader(JSON.stringify({Authorization: 'Bearer ' + token}));
    }""".replace('SOURCE_URL', json.dumps(base))
    sources = [
        dict(schema='trnovel-booksource/v2', name='脚本测试源', url=base, loginUrl='@js:' + login_script),
        dict(schema='trnovel-booksource/v2', name='普通测试源', url=base + '/public'),
        dict(schema='trnovel-booksource/v2', name='浏览器测试源', url=base + '/browser',
             loginUrl=base + '/browser-login'),
    ]
    heading = dict(via='css', select='h1', extract='text')
    link = dict(via='css', select='a', extract={'attr': 'href'})
    for source in sources:
        source.update(bookInfo=dict(name=heading, tocUrl=link),
                      toc=dict(list=link, name=heading, url=link), content=dict(value=heading))
    (data / 'book_sources.json').write_text(json.dumps({'book_sources': sources}))
    (data / 'source-state' / state_name).write_text(json.dumps(old_state))
    (data / 'source-state' / browser_state_name).write_text(json.dumps(old_state))


app = App(seed=seed)
try:
    path = app.root / '.trnovel/data/source-state' / state_name
    original = path.read_bytes()
    app.click(*find(app, '网络小说'))
    wait_for(app, '已保存会话 · L 重新登录')
    app.save('book-source-saved-session')
    app.send('\r')
    wait_for(app, '选择书籍')
    app.send('b')
    wait_for(app, '已保存会话 · L 重新登录')
    app.send('L')
    wait_for(app, '书源登录 · 脚本测试源')

    app.send('\r')
    wait_for(app, 'rejected')
    assert path.read_bytes() == original
    app.send('q')
    app.send('\r')
    wait_for(app, 'Esc 放弃等待并返回')
    app.send('\x1b')
    wait_for(app, '已保存会话 · L 重新登录')
    release.set()
    app.pump(.6)
    assert path.read_bytes() == original

    app.click(*find(app, '书源 ▾'))
    login_row = next(y for y, row in enumerate(app.rows())
                     if '重新登录' in row and '已保存会话' not in row)
    app.click(*find_on_row(app, '重新登录', login_row))
    wait_for(app, '书源登录 · 脚本测试源')
    app.send('\r')
    wait_for(app, '选择书籍')
    state = json.loads(path.read_text())
    assert state['login_header'] == {'Authorization': 'Bearer new'}, state
    assert state['cookies'] == {} and state['kv'] == old_state['kv'], state
    assert state['variable'] == old_state['variable'] and requests == [None, None, None], state

    app.send('b')
    wait_for(app, '已保存会话 · L 重新登录')
    app.send('j')
    app.send('L')
    assert '选择书源' in app.text(), app.text()
    app.send('j')
    app.send('l')
    wait_for(app, '书源登录 · 浏览器测试源')
    app.save('book-source-browser-login')

    if '--browser' in sys.argv:
        browser_path = path.with_name(browser_state_name)
        original = browser_path.read_bytes()

        app.send('\r')
        wait_for(app, '等待浏览器登录')
        assert browser_opened.wait(10), 'browser did not open local login page'
        app.send('\x1b')
        wait_for(app, '选择书源')
        assert browser_path.read_bytes() == original

        browser_opened.clear()
        app.send('jj')
        app.send('L')
        wait_for(app, '书源登录 · 浏览器测试源')
        app.send('\r')
        wait_for(app, '等待浏览器登录')
        assert browser_opened.wait(10), 'browser did not reopen local login page'
        app.send('\r')
        wait_for(app, '选择书籍')
        state = json.loads(browser_path.read_text())
        assert state['cookies'] == {'127.0.0.1': 'session=fresh'}, state
        assert state['login_header'] == {} and state['kv'] == old_state['kv'], state
        print('PASS: local browser login replaces credentials and browser cancellation preserves them')
finally:
    release.set()
    app.close()
    server.shutdown()
    server.server_close()

print('PASS: Enter selects books, L opens login, and failed or cancelled login preserves the saved session')
