import { observer } from 'mobx-react-lite'
import { ListMusic, X, ArrowRight } from 'lucide-react'
import { tr, songTitle } from './i18n.mjs'
import { usePlayer, usePresence } from './shared.jsx'
import ThemePicker from './ThemePicker.jsx'
export const Dialogs = observer(function Dialogs() {
  const player = usePlayer()
  const [dialog, ref] = usePresence(player.dialog, 'modal')
  if (!dialog) return null
  return (
    <div
      ref={ref}
      inert={!player.dialog}
      className={['shade', dialog === 'themeColor' ? 'color-shade' : ''].filter(Boolean).join(' ')}
      onClick={(event) => {
        if (event.currentTarget === event.target) player.setDialog('')
      }}
    >
      <section className="dialog" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
        <button className="close" onClick={() => player.setDialog('')} title={tr('关闭')}>
          <X />
        </button>
        {dialog === 'themeColor' ? (
          <ThemePicker
            color={player.savedColor}
            onPreview={player.setColorPreview}
            onApply={player.applyColor}
            onCancel={() => player.setDialog('')}
          />
        ) : dialog === 'login' ? (
          <Login />
        ) : ['new', 'rename'].includes(dialog) ? (
          <PlaylistForm dialog={dialog} />
        ) : dialog === 'add' ? (
          <PlaylistPicker />
        ) : (
          <Confirmation dialog={dialog} />
        )}
      </section>
    </div>
  )
})
const Login = observer(function Login() {
  const player = usePlayer()
  return (
    <form
      className="server-form"
      onSubmit={(event) => {
        event.preventDefault()
        player.connect(event)
      }}
    >
      <h2 id="dialog-title">{tr('连接服务器')}</h2>
      <div className="source-switch" role="group" aria-label={tr('服务器类型')}>
        {['fnos', 'navidrome'].map((type) => (
          <button
            key={type}
            type="button"
            disabled={player.state.navConnecting}
            aria-pressed={player.loginType === type}
            onClick={() => player.chooseServerType(type)}
          >
            {type === 'fnos' ? tr('飞牛音乐') : 'Navidrome'}
          </button>
        ))}
      </div>
      {player.loginError ? <p role="alert">{player.loginError}</p> : null}
      {player.loginType === 'fnos' ? (
        <>
          {!player.loginError ? (
            <p>{tr('请在飞牛官方页面登录。验证通过后，播放器会加密保存本次会话，供下次启动时自动连接。')}</p>
          ) : null}
          <label>
            {tr('飞牛 ID')}
            <input
              value={player.fnid}
              onInput={(event) => player.setFnid(event.target.value)}
              autoComplete="off"
              placeholder={tr('输入你的 FN ID')}
              maxLength="64"
              required
            />
          </label>
        </>
      ) : (
        <>
          <label>
            {tr('服务器地址')}
            <input
              value={player.address}
              onInput={(event) => player.setAddress(event.target.value)}
              disabled={player.state.navConnecting}
              type="url"
              autoComplete="off"
              placeholder="https://music.example.com"
              required
            />
          </label>
          <label>
            {tr('用户名')}
            <input
              value={player.username}
              onInput={(event) => player.setUsername(event.target.value)}
              disabled={player.state.navConnecting}
              autoComplete="username"
              required
            />
          </label>
          <label>
            {tr('密码')}
            <input
              type="password"
              name="password"
              disabled={player.state.navConnecting}
              autoComplete="off"
              required
            />
          </label>
          <p>{tr('密码由 Windows 加密保存在本机。远程连接请使用 HTTPS。')}</p>
        </>
      )}
      <button className="primary" disabled={player.state.navConnecting}>
        {player.state.navConnecting
          ? tr('正在验证账号')
          : player.loginError
            ? tr('重新连接')
            : player.loginType === 'fnos'
              ? tr('打开官方登录页')
              : tr('连接')}
        <ArrowRight />
      </button>
    </form>
  )
})
const PlaylistForm = observer(function PlaylistForm({ dialog }) {
  const player = usePlayer()
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault()
        player.saveSet()
      }}
    >
      <h2 id="dialog-title">{dialog === 'new' ? tr('新建歌单') : tr('修改歌单名称')}</h2>
      <label>
        {tr('歌单名称')}
        <input
          value={player.draft}
          onInput={(event) => player.setDraft(event.target.value)}
          maxLength="64"
          required
        />
      </label>
      <button className="primary">{tr('保存')}</button>
    </form>
  )
})
const PlaylistPicker = observer(function PlaylistPicker() {
  const player = usePlayer()
  return (
    <div>
      <h2 id="dialog-title">{tr('添加到歌单')}</h2>
      <p>
        {songTitle(player.selected?.title) || tr('已选择 {count} 首歌曲', { count: player.selection.size })}
      </p>
      <div className="pick-list">
        {player.playlists.map((item) => (
          <button key={item.guid} onClick={() => player.addToSet(item)}>
            <ListMusic />
            {item.name}
          </button>
        ))}
        {!player.playlists.length ? (
          <button onClick={() => player.manage('new')}>{tr('创建歌单')}</button>
        ) : null}
      </div>
    </div>
  )
})
const Confirmation = observer(function Confirmation({ dialog }) {
  const player = usePlayer()
  const text = player.confirmation(dialog)
  if (!text) return null
  return (
    <div>
      <h2 id="dialog-title">{text[0]}</h2>
      {player.account && ['deleteTrack', 'deleteTracks', 'delete', 'disconnect'].includes(dialog) ? (
        <p>
          <b>{player.account}</b>
        </p>
      ) : null}
      <p>{text[1]}</p>
      {dialog === 'deleteTracks' ? (
        <ol className="pick-list delete-preview">
          {player.selectedTracks.map((track) => (
            <li key={track.id}>
              <b>{songTitle(track.title)}</b> · {track.artist}
            </li>
          ))}
        </ol>
      ) : null}
      <div className="actions">
        <button className="soft" onClick={() => player.setDialog('')}>
          {tr('取消')}
        </button>
        {dialog === 'deleteTrack' || dialog === 'deleteTracks' ? (
          <button
            className="primary danger"
            disabled={
              dialog === 'deleteTracks'
                ? !!player.batchDeleteReason
                : !player.selected || !!player.deleteUnavailable(player.selected)
            }
            onClick={player.approve}
          >
            {tr('永久删除')}
          </button>
        ) : (
          <button className="primary" onClick={player.approve}>
            {tr('确认')}
          </button>
        )}
      </div>
    </div>
  )
})
