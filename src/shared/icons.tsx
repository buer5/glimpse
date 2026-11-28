/**
 * App icons, drawn from Lucide (consistent 24px grid, round caps and joins). The wrappers keep
 * the app's own names so call sites read by meaning, and set one stroke weight for the whole UI.
 */
import {
  ArrowUp,
  BookOpen,
  Bot,
  Brain,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Clock,
  Copy,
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
  Globe,
  History,
  List,
  ListChecks,
  Menu,
  MessageCircle,
  Moon,
  PanelBottom,
  Pencil,
  Pin,
  Plus,
  Rocket,
  ScanEye,
  Search,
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
  X,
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
export const ChatIcon = icon(MessageCircle);
export const HistoryIcon = icon(History);
export const BookIcon = icon(BookOpen);
export const SettingsIcon = icon(Settings);
export const SearchIcon = icon(Search);
export const PlusIcon = icon(Plus);
export const TrashIcon = icon(Trash2);
export const EditIcon = icon(Pencil);
export const SunIcon = icon(Sun);
export const MoonIcon = icon(Moon);
export const UploadIcon = icon(Upload);
export const CheckIcon = icon(Check);
export const ThumbDownIcon = icon(ThumbsDown);
export const ClockIcon = icon(Clock);
export const CopyIcon = icon(Copy);
export const MenuIcon = icon(Menu);
export const ArrowUpIcon = icon(ArrowUp);
export const ChevronLeftIcon = icon(ChevronLeft);
export const ChevronRightIcon = icon(ChevronRight);
export const ChevronDownIcon = icon(ChevronDown);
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
export const GlobeIcon = icon(Globe);
export const BrainIcon = icon(Brain);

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
