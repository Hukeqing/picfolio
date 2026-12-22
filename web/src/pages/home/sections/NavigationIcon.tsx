type IconName = 'user' | 'pictures' | 'tags' | 'intakes' | 'pending' | 'history' | 'channels' | 'connections' | 'rooms' | 'subscriptions' | 'events' | 'similar' | 'trash' | 'settings'

const paths: Record<IconName, JSX.Element> = {
  user: <><circle cx="12" cy="8" r="3.5"/><path d="M5 20a7 7 0 0 1 14 0"/></>,
  pictures: <><rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9" r="1.5"/><path d="m4 17 5-5 3.5 3.5 2.5-2.5 5 5"/></>,
  tags: <><path d="M3 12V5a2 2 0 0 1 2-2h7l9 9-9 9-9-9Z"/><circle cx="8" cy="8" r="1"/></>,
  intakes: <><path d="M4 5h16l1 10v4H3v-4L4 5Z"/><path d="M3 15h5l2 2h4l2-2h5M12 7v6m-3-3 3 3 3-3"/></>,
  pending: <><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></>,
  history: <><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5m4-1v5l3 2"/></>,
  channels: <><path d="m3 11 17-7-4 16-4-6-5-2-4-1Z"/><path d="m12 14 8-10"/></>,
  connections: <><path d="m10 13 4-4m-6 7H7a4 4 0 0 1 0-8h3m4 0h3a4 4 0 0 1 0 8h-3"/></>,
  rooms: <><path d="M4 5h16v11H9l-5 3V5Z"/><path d="M8 9h8m-8 3h5"/></>,
  subscriptions: <><path d="M4 6h16v13H4zM8 3h8"/><path d="m10 10 5 2.5-5 2.5z"/></>,
  events: <><path d="M5 4h14v16H5zM8 8h8M8 12h8M8 16h5"/></>,
  similar: <><rect x="3" y="3" width="13" height="13" rx="3"/><rect x="8" y="8" width="13" height="13" rx="3"/></>,
  trash: <><path d="M4 7h16M9 7V4h6v3m3 0-1 13H7L6 7m4 4v5m4-5v5"/></>,
  settings: <><circle cx="12" cy="12" r="3"/><path d="M19 12c0-.5 0-1-.2-1.5l1.5-1.1-1.5-2.6-1.8.6a7 7 0 0 0-2.5-1.5L14.2 4h-3l-.4 1.9a7 7 0 0 0-2.5 1.5l-1.8-.6L5 9.4l1.5 1.1a7 7 0 0 0 0 3L5 14.6l1.5 2.6 1.8-.6a7 7 0 0 0 2.5 1.5l.4 1.9h3l.4-1.9a7 7 0 0 0 2.5-1.5l1.8.6 1.5-2.6-1.5-1.1c.1-.5.2-1 .2-1.5Z"/></>
}

export default function NavigationIcon({ name }: { name: IconName }) {
  return <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">{paths[name]}</svg>
}
