/**
 * App icons, drawn from Lucide (consistent 24px grid, round caps and joins). The wrappers keep
 * the app's own names so call sites read by meaning, and set one stroke weight for the whole UI.
 */
import {
  ArrowUp,
  AudioLines,
  Bookmark,
  BookOpen,
  Bot,
  CalendarDays,
  ChartColumn,
  Captions,
  ExternalLink,
  NotebookPen,
  Cloud,
  CloudDrizzle,
  CloudFog,
  CloudLightning,
  CloudMoon,
  CloudRain,
  CloudSnow,
  CloudSun,
  MapPin,
  RefreshCw,
  Brain,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  ClipboardPaste,
  Clock,
  Copy,
  Download,
  Eye,
  EyeOff,
  File as FileGeneric,
  FileArchive,
  FileAudio,
  FileCode,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Folder,
  FolderOpen,
  Globe,
  HardDrive,
  History,
  List,
  ListChecks,
  House,
  Menu,
  MessageCircle,
  Mic,
  MicOff,
  Moon,
  PanelBottom,
  PanelLeft,
  PanelRight,
  Pencil,
  Pin,
  Play,
  Plug,
  Plus,
  Quote,
  Repeat,
  Rocket,
  ScanEye,
  Search,
  Server,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  SquareTerminal,
  Sun,
  ThumbsDown,
  Trash2,
  TriangleAlert,
  Upload,
  Volume2,
  X,
  Maximize2,
  Columns2,
  Zap,
  type LucideIcon,
  type LucideProps,
} from "lucide-react";

const STROKE = 1.75;

function icon(Glyph: LucideIcon) {
  return function AppIcon(props: LucideProps) {
    return <Glyph strokeWidth={STROKE} aria-hidden="true" {...props} />;
  };
}

export const ScanIcon = icon(ScanEye);
export const EyeOffIcon = icon(EyeOff);
export const EyeIcon = icon(Eye);
export const DockIcon = icon(PanelBottom);
export const ModeIcon = icon(SlidersHorizontal);
export const PinIcon = icon(Pin);
export const CloseIcon = icon(X);
export const ExpandIcon = icon(Maximize2);
export const ColumnsIcon = icon(Columns2);
export const ChatIcon = icon(MessageCircle);
export const HistoryIcon = icon(History);
export const BookIcon = icon(BookOpen);
export const SettingsIcon = icon(Settings);
export const ServerIcon = icon(Server);
export const SearchIcon = icon(Search);
export const PlusIcon = icon(Plus);
export const TrashIcon = icon(Trash2);
export const EditIcon = icon(Pencil);
export const SunIcon = icon(Sun);
export const MoonIcon = icon(Moon);
export const UploadIcon = icon(Upload);
export const CheckIcon = icon(Check);
export const ThumbDownIcon = icon(ThumbsDown);
export const ClipboardIcon = icon(ClipboardPaste);
export const ClockIcon = icon(Clock);
export const CopyIcon = icon(Copy);
export const DownloadIcon = icon(Download);
export const QuoteIcon = icon(Quote);
export const RepeatIcon = icon(Repeat);
export const MenuIcon = icon(Menu);
export const ArrowUpIcon = icon(ArrowUp);
export const ChevronLeftIcon = icon(ChevronLeft);
export const ChevronRightIcon = icon(ChevronRight);
export const ChevronDownIcon = icon(ChevronDown);
export const ChevronUpIcon = icon(ChevronUp);
export const AlertIcon = icon(TriangleAlert);
export const ListIcon = icon(List);
export const TerminalIcon = icon(SquareTerminal);
export const FileIcon = icon(FileText);
export const FolderIcon = icon(Folder);
export const FileGenericIcon = icon(FileGeneric);
export const FileArchiveIcon = icon(FileArchive);
export const FileAudioIcon = icon(FileAudio);
export const FileCodeIcon = icon(FileCode);
export const FileImageIcon = icon(FileImage);
export const FileSheetIcon = icon(FileSpreadsheet);
export const FileVideoIcon = icon(FileVideo);
export const AgentIcon = icon(Bot);
export const ChartIcon = icon(ChartColumn);
export const GlobeIcon = icon(Globe);
export const BrainIcon = icon(Brain);
export const TodayIcon = icon(CalendarDays);
export const HomeIcon = icon(House);
export const RefreshIcon = icon(RefreshCw);
export const MapPinIcon = icon(MapPin);
export const NoteIcon = icon(NotebookPen);
export const MicIcon = icon(Mic);
export const MicOffIcon = icon(MicOff);
export const HardDriveIcon = icon(HardDrive);
export const FolderOpenIcon = icon(FolderOpen);
export const VolumeIcon = icon(Volume2);
export const VoiceWaveIcon = icon(AudioLines);
export const CaptionsIcon = icon(Captions);
export const AnchorLeftIcon = icon(PanelLeft);
export const AnchorRightIcon = icon(PanelRight);
export const PlugIcon = icon(Plug);
export const PlayIcon = icon(Play);
export const BookmarkIcon = icon(Bookmark);
export const ExternalLinkIcon = icon(ExternalLink);

/** The glyph for a WMO weather code, as Open-Meteo reports it. */
export function WeatherIcon({ code, day = true, ...props }: LucideProps & { code: number; day?: boolean }) {
  const Glyph =
    code === 0 ? (day ? Sun : Moon)
    : code <= 2 ? (day ? CloudSun : CloudMoon)
    : code === 3 ? Cloud
    : code <= 48 ? CloudFog
    : code <= 57 ? CloudDrizzle
    : code <= 67 || (code >= 80 && code <= 82) ? CloudRain
    : code <= 86 ? CloudSnow
    : CloudLightning;
  return <Glyph strokeWidth={STROKE} aria-hidden="true" {...props} />;
}

/** Agent permission modes, one glyph each (coloured where they are listed). */
export const PlanModeIcon = icon(ListChecks);
export const ReadOnlyModeIcon = icon(Eye);
export const DefaultModeIcon = icon(ShieldCheck);
export const AutoModeIcon = icon(Zap);
export const TurboModeIcon = icon(Rocket);

/** Filled square reads better than an outline for "stop" at button size. */
export function StopIcon(props: LucideProps) {
  return <Square strokeWidth={STROKE} fill="currentColor" aria-hidden="true" {...props} />;
}
