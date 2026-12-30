import { observer } from 'mobx-react-lite'
import {
  Heart,
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Shuffle,
  Repeat,
  Repeat1,
  Volume2,
  VolumeX,
  ListMusic,
  ChevronDown,
  ChevronsUp,
} from 'lucide-react'
import { tr, songTitle } from './i18n.mjs'
import { playMode } from './player.mjs'
import { Icon, usePlayer, TrackByline } from './shared.jsx'
import SeekBar from './SeekBar.jsx'
export const PlayerBar = observer(function PlayerBar() {
  const player = usePlayer()
  return (
    <footer inert={!!player.dialog}>
      <div className="now">
        <button className="art" disabled={!player.active} title={tr('查看播放详情')} onClick={player.details}>
          <img src={player.state.picture || '/cover-fallback.svg'} onError={player.coverFallback} alt="" />
        </button>
        <div>
          <button
            className="song-title"
            disabled={!player.active}
            title={tr('查看播放详情')}
            onClick={player.details}
          >
            <b>{songTitle(player.active?.title) || tr('尚未播放')}</b>
          </button>
          {player.active ? <TrackByline track={player.active} /> : <p>{tr('选择一首歌曲')}</p>}
        </div>
      </div>
      <button
        className={['favorite', player.position.liked ? 'heart' : ''].filter(Boolean).join(' ')}
        title={tr('喜欢')}
        disabled={!player.active}
        onClick={() => player.send('like')}
      >
        <Heart />
      </button>
      <div className="transport">
        <div>
          <button onClick={() => player.send('mode')} title={tr(playMode[player.position.mode])}>
            <Icon
              as={
                player.position.mode === 'one'
                  ? Repeat1
                  : player.position.mode === 'shuffle'
                    ? Shuffle
                    : Repeat
              }
              size={17}
            />
          </button>
          <button onClick={() => player.send('prev')} title={tr('上一首')}>
            <SkipBack fill="currentColor" />
          </button>
          <button
            className="play"
            onClick={(event) => event.detail < 2 && player.send('toggle')}
            title={player.position.playing ? tr('暂停') : tr('播放')}
          >
            <Icon as={player.position.playing ? Pause : Play} size={21} fill="currentColor" />
          </button>
          <button onClick={() => player.send('next')} title={tr('下一首')}>
            <SkipForward fill="currentColor" />
          </button>
          <button
            title={tr('播放队列')}
            aria-expanded={player.queueOpen}
            onClick={() => player.setQueueOpen(!player.queueOpen)}
          >
            <ListMusic />
          </button>
        </div>
        <SeekBar key={player.active?.id} />
      </div>
      <button
        className="detail-toggle"
        aria-expanded={player.drawer}
        disabled={!player.active}
        title={player.drawer ? tr('收起歌曲详情') : tr('展开歌曲详情')}
        onClick={player.details}
      >
        {player.drawer ? <ChevronDown size={22} /> : <ChevronsUp size={22} />}
      </button>
      <div className="volume">
        <button onClick={player.mute} title={tr('静音')}>
          <Icon as={player.position.volume > 0 ? Volume2 : VolumeX} />
        </button>
        <input
          type="range"
          min="0"
          max="1"
          step=".01"
          style={{ '--v': player.position.volume * 100 + '%' }}
          value={player.position.volume}
          aria-label={tr('音量')}
          onInput={(event) => player.changeVolume(+event.target.value)}
        />
      </div>
    </footer>
  )
})
