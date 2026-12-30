import { observer } from 'mobx-react-lite'
import {
  AudioLines,
  Cloud,
  ChevronRight,
  Play,
  Pause,
  FolderPlus,
  Disc3,
  Plus,
  Headphones,
  ArrowUpRight,
} from 'lucide-react'
import { tr, songTitle } from './i18n.mjs'
import { sourceNames } from './player.mjs'
import { clock } from './music.mjs'
import { Icon, usePlayer, TrackByline, libNav } from './shared.jsx'
export const Home = observer(function Home() {
  const player = usePlayer()
  return (
    <>
      <article
        className={[
          'hero',
          player.state.picture ? 'ambient' : '',
          player.homeLyrics.length ? 'has-lyrics' : '',
        ]
          .filter(Boolean)
          .join(' ')}
      >
        <div className="hero-meta">
          <div className="kicker">
            <Headphones size={16} />
            {player.active ? tr('正在播放') : tr('我的音乐库')}
          </div>
          <h1>{songTitle(player.active?.title) || tr('随时听你的音乐')}</h1>
          {player.active ? (
            <TrackByline track={player.active} />
          ) : (
            <p>{tr('连接自己的音乐服务器，或直接播放电脑上的音乐。')}</p>
          )}
          <div className="actions">
            {player.active ? (
              <button className="primary" onClick={(event) => event.detail < 2 && player.send('toggle')}>
                <Icon as={player.position.playing ? Pause : Play} fill="currentColor" />
                {player.position.playing ? tr('暂停') : tr('继续播放')}
              </button>
            ) : player.localAvailable ? (
              <button className="primary" onClick={player.playAll}>
                <Play fill="currentColor" />
                {tr('播放音乐')}
              </button>
            ) : !player.showNas ? (
              <button className="primary" onClick={() => player.send('addFiles')}>
                <Plus />
                {tr('添加歌曲')}
              </button>
            ) : player.state.connected ? (
              <button className="primary" onClick={() => player.go('songs')}>
                <Cloud />
                {tr('浏览曲库')}
              </button>
            ) : (
              <button className="primary" onClick={player.userMenu}>
                <Cloud />
                {player.state.restoring ? tr('正在恢复连接') : tr('连接服务器')}
              </button>
            )}
            {player.active ? (
              <button className="glass" onClick={player.details}>
                <AudioLines />
                {tr('播放详情')}
              </button>
            ) : player.showLocal ? (
              <button className="glass" onClick={() => player.send('addFolder')}>
                <FolderPlus />
                {tr('导入文件夹')}
              </button>
            ) : null}
          </div>
        </div>
        <HeroLyrics />
        {player.active ? (
          <img
            className="hero-cover"
            src={player.state.picture || '/cover-fallback.svg'}
            onError={player.coverFallback}
            alt=""
          />
        ) : null}
      </article>
      <div className="section-title">
        <h2>{tr('音乐库')}</h2>
        <button onClick={() => player.go('settings')}>
          {tr('{source}来源', { source: tr(sourceNames[player.source]) })}
          <ChevronRight size={15} />
        </button>
      </div>
      <div className="sources">
        {libNav.map(([k, n, I]) => (
          <button className={k} key={k} onClick={() => player.go(k)}>
            <div className="square">
              <I size={22} />
            </div>
            <b>{tr(n)}</b>
            <ChevronRight size={16} />
          </button>
        ))}
      </div>
      <div className="section-title">
        <h2>{player.history.length ? tr('最近播放') : tr('可播放歌曲')}</h2>
        <button onClick={() => player.go(player.history.length ? 'recent' : 'songs')}>
          {tr('查看全部')}
          <ChevronRight size={15} />
        </button>
      </div>
      {!player.rows.length ? (
        <div className="empty-line">
          <Disc3 size={24} />
          <p>{tr('播放过的歌曲会显示在这里')}</p>
          <button className="textbtn" onClick={() => player.go('songs')}>
            {tr('浏览歌曲')}
            <ArrowUpRight size={15} />
          </button>
        </div>
      ) : null}
    </>
  )
})
const HeroLyrics = observer(function HeroLyrics() {
  const player = usePlayer()
  return (
    <>
      {player.homeLyrics.length ? (
        <div
          className={[
            'hero-lines',
            player.settings.lyricProgress && player.position.lyricIndex != null ? 'progressive' : '',
          ]
            .filter(Boolean)
            .join(' ')}
          role="group"
          aria-label={tr('同步歌词')}
          style={{ '--fill': player.position.lyricProgress / 10 + '%' }}
        >
          {player.homeLyrics.map((line) => (
            <button
              className={['hero-line', line.offset === 0 ? 'center' : ''].filter(Boolean).join(' ')}
              key={player.active.id + ':' + line.ms}
              style={{ '--offset': line.offset }}
              aria-current={line.offset === 0 && player.position.lyricIndex != null ? 'true' : null}
              title={line.text + tr(' · 跳转到 ') + clock(line.ms)}
              onClick={() => player.send('seek', { id: player.active.id, ms: line.ms })}
            >
              <span>{line.parts[0]}</span>
              {!line.offset && line.parts[1] ? <span>{line.parts[1]}</span> : null}
            </button>
          ))}
        </div>
      ) : null}
    </>
  )
})
