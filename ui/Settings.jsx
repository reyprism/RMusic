import { observer } from 'mobx-react-lite'
import { Cloud, Database, ChevronRight, FolderOpen, Music2, Plus, RefreshCw, Trash2 } from 'lucide-react'
import { tr, quantity } from './i18n.mjs'
import { themeNames, sourceNames, dockNames, usernameLabel } from './player.mjs'
import { bytes } from './music.mjs'
import { colorName } from './theme.mjs'
import { shortcutLabels, shortcutText } from './preferences.mjs'
import { CommitRange, usePlayer } from './shared.jsx'
export const Settings = observer(function Settings() {
  const player = usePlayer()
  return (
    <>
      <div className="heading">
        <h1>{player.title}</h1>
      </div>
      <LibrarySettings />
      <Servers />
      <Appearance />
      <Playback />
      <MiniSettings />
      <LocalFiles />
      <Updates />
    </>
  )
})
const LibrarySettings = observer(function LibrarySettings() {
  const player = usePlayer()
  return (
    <>
      <h3>{tr('音乐库')}</h3>
      <div className="panel">
        <div className="row">
          <div className="grow">
            <b>{tr('歌曲来源')}</b>
            <p>{tr('用于浏览音乐库和搜索，不改变正在播放的队列')}</p>
          </div>
          <div className="source-switch" role="group" aria-label={tr('歌曲来源')}>
            {Object.entries(sourceNames).map(([key, label]) => (
              <button
                key={key}
                aria-pressed={player.source === key}
                onClick={() => player.options('musicSource', key)}
              >
                {tr(label)}
              </button>
            ))}
          </div>
        </div>
        <button className="row cache-entry" onClick={() => player.go('cache')}>
          <Database size={18} />
          <b>{tr('播放缓存')}</b>
          <span>
            {quantity(player.state.cached.length)} · {bytes(player.state.used)} / {bytes(player.cap)}
          </span>
          <ChevronRight size={17} />
        </button>
      </div>
    </>
  )
})
const Servers = observer(function Servers() {
  const player = usePlayer()
  return (
    <>
      <div className="section-title" id="servers">
        <h3>{tr('音乐服务器')}</h3>
        <button disabled={player.state.connecting} onClick={() => player.login()}>
          <Plus />
          {tr('添加服务器')}
        </button>
      </div>
      <div className="panel server-list">
        {!player.settings.servers?.length ? (
          <div className="row">
            <div className="square">
              <Cloud />
            </div>
            <div className="grow">
              <b>{tr('飞牛音乐 / Navidrome')}</b>
              <p>{tr('添加多个服务器，随时切换曲库。')}</p>
            </div>
          </div>
        ) : null}
        {(player.settings.servers || []).map((item) => (
          <div className="row" key={item.scope}>
            <div className="square">
              <Cloud />
            </div>
            <div className="grow">
              <b title={item.address}>{item.address}</b>
              <p>
                {item.kind === 'navidrome' ? 'Navidrome' : tr('飞牛音乐')} ·{' '}
                {item.scope === player.settings.scope && player.fnRole ? (
                  <span>{player.fnRole} · </span>
                ) : null}{' '}
                {usernameLabel(item.username)}{' '}
                {item.scope === player.settings.scope ? (
                  <span className={player.state.connected ? 'online' : ''}>
                    {' '}
                    ·{' '}
                    {player.state.connected
                      ? tr('已连接')
                      : player.state.restoring
                        ? tr('正在恢复连接')
                        : tr('离线')}
                  </span>
                ) : null}
              </p>
            </div>
            {item.scope === player.settings.scope && player.state.connected ? (
              <button
                className="soft"
                disabled={player.state.connecting}
                onClick={() => player.setDialog('disconnect')}
              >
                {tr('断开连接')}
              </button>
            ) : (
              <button
                className="soft"
                disabled={player.state.connecting}
                onClick={() => player.send('switchServer', { id: item.scope })}
              >
                {item.scope === player.settings.scope ? tr('重新连接') : tr('切换')}
              </button>
            )}
            {item.scope === player.settings.scope && player.fnRole ? (
              <button
                className="soft"
                disabled={player.state.connecting}
                onClick={() => player.switchFnAccount(item)}
              >
                {tr('切换账号')}
              </button>
            ) : (
              <button
                className="server-action"
                disabled={player.state.connecting}
                title={tr('重新登录')}
                onClick={() => player.login(item)}
              >
                <RefreshCw size={16} />
              </button>
            )}
            <button
              className="server-action"
              disabled={player.state.connecting}
              title={tr('移除服务器')}
              onClick={() => player.confirmRemoveServer(item)}
            >
              <Trash2 size={16} />
            </button>
          </div>
        ))}
        {player.state.connecting ? (
          <div className="row">
            <p className="grow">
              {player.state.restoring
                ? tr('正在恢复连接')
                : player.state.checking
                  ? tr('正在验证账号')
                  : tr('请在官方窗口完成登录')}
            </p>
            {!player.state.navConnecting && !player.state.checking ? (
              <button className="soft" onClick={() => player.send('connect')}>
                {tr('打开登录页')}
              </button>
            ) : null}
            <button className="soft" onClick={() => player.send('cancelLogin')}>
              {tr('取消')}
            </button>
          </div>
        ) : null}
      </div>
    </>
  )
})
const Appearance = observer(function Appearance() {
  const player = usePlayer()
  return (
    <>
      <h3>{tr('外观')}</h3>
      <div className="panel">
        <div className="row">
          <label className="grow" htmlFor="language">
            <b>{tr('界面语言')}</b>
          </label>
          <select
            id="language"
            value={player.settings.language || 'system'}
            onChange={(event) => player.options('language', event.target.value)}
          >
            <option value="system">{tr('跟随系统')}</option>
            <option value="zh-CN" lang="zh-CN">
              简体中文
            </option>
            <option value="en" lang="en">
              English
            </option>
          </select>
        </div>
        <div className="row">
          <div className="grow">
            <b>{tr('主题')}</b>
            <p>{tr('迷你播放器停靠时文字跟随任务栏，悬浮时跟随主窗口')}</p>
          </div>
          <div className="source-switch themes" role="group" aria-label={tr('主题')}>
            {Object.entries(themeNames).map(([k, name]) => (
              <button
                key={k}
                aria-pressed={(player.settings.theme || 'system') === k}
                onClick={() => player.options('theme', k)}
              >
                {tr(name)}
              </button>
            ))}
          </div>
        </div>
        <button
          className="row color-entry"
          aria-haspopup="dialog"
          aria-label={tr('主题色，') + tr(colorName(player.savedColor)) + ' ' + player.savedColor}
          onClick={() => player.setDialog('themeColor')}
        >
          <span className="grow">
            <b>{tr('主题色')}</b>
            <span>{tr('用于导航、播放控件、歌词和迷你播放器')}</span>
          </span>
          <span className="color-choice">
            <span className="color-chip" />
            {tr(colorName(player.themeColor))} <code>{player.themeColor}</code>
            <ChevronRight size={16} />
          </span>
        </button>
      </div>
    </>
  )
})
const Playback = observer(function Playback() {
  const player = usePlayer()
  return (
    <>
      <h3>{tr('播放设置')}</h3>
      <div className="panel">
        <div className="row">
          <div className="grow">
            <b>{tr('锁屏时自动暂停')}</b>
            <p>{tr('Windows 锁屏时暂停音乐，解锁后可手动继续播放')}</p>
          </div>
          <button
            className="switch"
            role="switch"
            aria-label={tr('锁屏时自动暂停')}
            aria-checked={player.settings.pauseOnLock !== false}
            onClick={() => player.options('pauseOnLock', player.settings.pauseOnLock === false)}
          >
            <span />
          </button>
        </div>
        <div className="row">
          <div className="grow">
            <b>{tr('全局快捷键')}</b>
            <p>
              {player.settings.hotkeys || player.shortcutSetup
                ? tr('点击组合键后按下新快捷键，按 Esc 取消录制')
                : tr('在其他应用中也能控制播放和主窗口，开启后可自定义')}
            </p>
          </div>
          <button
            className="switch"
            role="switch"
            aria-label={tr('全局快捷键')}
            aria-checked={!!player.settings.hotkeys}
            onClick={player.toggleHotkeys}
          >
            <span />
          </button>
        </div>
        {player.settings.hotkeys || player.shortcutSetup ? (
          <div className="shortcut-settings">
            <div className="shortcut-grid">
              {Object.entries(shortcutLabels).map(([action, label]) => (
                <div className="shortcut-row" key={action}>
                  <span>{tr(label)}</span>
                  <button
                    className="shortcut-key"
                    aria-label={tr('设置快捷键 · ') + tr(label)}
                    aria-pressed={player.recording === action}
                    onClick={() => player.recordShortcut(player.recording === action ? '' : action)}
                    onBlur={() => player.recordShortcut('')}
                  >
                    <kbd>
                      {player.recording === action
                        ? tr('请按组合键…')
                        : shortcutText(player.settings.shortcuts[action], tr)}
                    </kbd>
                  </button>
                </div>
              ))}
            </div>
            <button className="textbtn" onClick={() => player.options('shortcuts', {})}>
              {tr('恢复默认快捷键')}
            </button>
          </div>
        ) : null}
      </div>
    </>
  )
})
const MiniSettings = observer(function MiniSettings() {
  const player = usePlayer()
  return (
    <>
      <div className="section-title">
        <h3>{tr('迷你播放器')}</h3>
        <button
          className="switch"
          role="switch"
          aria-label={tr('迷你播放器')}
          aria-checked={player.settings.miniEnabled !== false}
          onClick={() => player.options('miniEnabled', player.settings.miniEnabled === false)}
        >
          <span />
        </button>
      </div>
      {player.settings.miniEnabled !== false ? (
        <div className="panel">
          <div className="row">
            <div className="grow">
              <b>{tr('显示位置')}</b>
              <p>{tr('拖动文字或左侧空白，靠近任务栏时自动吸附')}</p>
            </div>
            <select
              aria-label={tr('显示位置')}
              value={player.settings.dock}
              onChange={(event) => player.send(event.target.value)}
            >
              {Object.entries(dockNames).map(([k, n]) => (
                <option key={k} value={k}>
                  {tr(n)}
                </option>
              ))}
            </select>
          </div>
          {[
            ['pinned', '桌面悬浮时置顶'],
            ['locked', '锁定位置'],
            ['autoHide', '全屏应用中隐藏'],
          ].map(([key, name]) => (
            <div className="row" key={key}>
              <b className="grow">{tr(name)}</b>
              <button
                className="switch"
                role="switch"
                aria-checked={player.settings[key]}
                aria-label={tr(name)}
                onClick={() => player.options(key, !player.settings[key])}
              >
                <span />
              </button>
            </div>
          ))}
          <div className="row">
            <b className="grow">{tr('不透明度')}</b>
            <CommitRange
              type="range"
              min="45"
              max="100"
              value={player.opacity}
              aria-label={tr('不透明度')}
              onInput={(event) => player.setOpacityDraft(+event.target.value)}
              onCommit={player.commitOpacity}
            />
            <output className="opacity-value">{player.opacity}%</output>
          </div>
        </div>
      ) : null}
      <h3>{tr('歌词')}</h3>
      <div className="panel">
        <div className="row">
          <div className="grow">
            <b>{tr('随播放进度着色')}</b>
            <p>{tr('首页、播放详情和迷你播放器用主题色标出当前行已唱过的部分')}</p>
          </div>
          <button
            className="switch"
            role="switch"
            aria-checked={player.settings.lyricProgress}
            aria-label={tr('歌词随播放进度着色')}
            onClick={() => player.options('lyricProgress', !player.settings.lyricProgress)}
          >
            <span />
          </button>
        </div>
      </div>
    </>
  )
})
const LocalFiles = observer(function LocalFiles() {
  const player = usePlayer()
  return (
    <>
      <div className="section-title">
        <h3>{tr('本地音乐文件夹')}</h3>
        <button onClick={() => player.send('addFolder')}>
          <Plus />
          {tr('添加')}
        </button>
      </div>
      <div className="panel">
        {(player.settings.folders || []).map((path) => (
          <div className="row" key={path}>
            <FolderOpen />
            <p className="grow path" title={path}>
              {path}
            </p>
            <button
              title={tr('停止扫描，不删除文件')}
              onClick={() => player.send('removeFolder', { id: path })}
            >
              {tr('移除')}
            </button>
          </div>
        ))}
        {!player.settings.folders.length ? (
          <div className="row">
            <p>{tr('尚未添加文件夹，导入的原文件会保留在原处。')}</p>
          </div>
        ) : null}
      </div>
      <div className="section-title">
        <h3>
          {tr('单独导入的歌曲 ·')} {player.settings.files?.length || 0}
        </h3>
        <button onClick={() => player.send('addFiles')}>
          <Plus />
          {tr('添加')}
        </button>
      </div>
      <div className="panel file-list">
        {(player.settings.files || []).map((path) => (
          <div className="row" key={path}>
            <Music2 />
            <p className="grow path" title={path}>
              {path}
            </p>
            <button
              title={tr('仅移除单独导入记录，保留原文件')}
              onClick={() => player.send('removeFile', { id: path })}
            >
              {tr('移除')}
            </button>
          </div>
        ))}
        {!player.settings.files?.length ? (
          <div className="row">
            <p>{tr('将音频文件或文件夹拖入主窗口即可导入。')}</p>
          </div>
        ) : null}
      </div>
    </>
  )
})
const Updates = observer(function Updates() {
  const player = usePlayer()
  return (
    <>
      <h3>{tr('版本更新')}</h3>
      {player.state.update ? (
        <div className="panel">
          <div className="row">
            <div className="grow">
              <b>RMusic v{player.state.update.current}</b>
              <p>{player.updateStatus}</p>
            </div>
            {player.state.update.enabled ? (
              <button
                className="soft"
                disabled={player.updateBusy}
                onClick={() => player.send('checkUpdate')}
              >
                <RefreshCw size={15} />
                {tr('检查更新')}
              </button>
            ) : null}
            {player.state.update.latest ? (
              <button
                className="primary"
                disabled={player.updateBusy}
                onClick={() => player.send('downloadUpdate')}
              >
                {tr('更新并重启')}
              </button>
            ) : null}
          </div>
          {player.state.update.enabled ? (
            <div className="row">
              <b className="grow">{tr('启动时自动检查更新')}</b>
              <button
                className="switch"
                role="switch"
                aria-label={tr('启动时自动检查更新')}
                aria-checked={player.settings.autoUpdate}
                onClick={() => player.options('autoUpdate', !player.settings.autoUpdate)}
              >
                <span />
              </button>
            </div>
          ) : null}
        </div>
      ) : null}
    </>
  )
})
export const Cache = observer(function Cache() {
  const player = usePlayer()
  return (
    <>
      <div className="heading">
        <h1>{player.title}</h1>
      </div>
      <div className="panel quota">
        <div className="barline">
          <b>
            {tr('已用')} {bytes(player.state.used)} <span> / {bytes(player.cap)}</span>
          </b>
          <button onClick={() => player.setDialog('clear')} disabled={!player.state.used}>
            <Trash2 size={15} />
            {tr('清理缓存')}
          </button>
        </div>
        <progress value={player.capPercent} max="100" />
        <p className={player.state.fallback ? 'warn' : ''}>
          {player.state.fallback
            ? tr('目录不可用，缓存已暂停，请更改目录。')
            : tr('按首次写入顺序清理最早的文件。重听不改变顺序，本地原曲不受影响。')}
        </p>
        <div className="row">
          <div className="grow">
            <b>{tr('缓存目录')}</b>
            <p className="path" title={player.settings.cacheRoot}>
              {player.settings.cacheRoot}
            </p>
          </div>
          <button className="soft" onClick={() => player.setDialog('move')}>
            <FolderOpen size={16} />
            {tr('更改目录')}
          </button>
        </div>
        <div className="row">
          <div className="grow">
            <b>{tr('最大容量')}</b>
            <p>
              {player.maxVal === null
                ? tr('请输入 0 至 1024 GB')
                : player.willEvict
                  ? tr('保存后预计清理 ') + bytes(player.willEvict)
                  : tr('设为 0 可关闭音频缓存')}
            </p>
          </div>
          <div className="number">
            <input
              type="number"
              min="0"
              max="1024"
              step="any"
              value={player.quota}
              onInput={(event) => player.setQuota(event.target.value)}
              aria-label={tr('缓存上限 GB')}
              onKeyDown={(event) => {
                if (event.key === 'Enter') player.applyCap(event)
              }}
            />{' '}
            GB{' '}
          </div>
          <button
            className="primary"
            onClick={player.applyCap}
            disabled={
              player.maxVal === null || (player.maxVal === player.settings.maxMib && !player.state.fallback)
            }
          >
            {tr('保存')}
          </button>
        </div>
      </div>
      <div className="section-title">
        <h2>{tr('可离线播放')}</h2>
        <span>{quantity(player.state.cached.length)}</span>
      </div>
    </>
  )
})
