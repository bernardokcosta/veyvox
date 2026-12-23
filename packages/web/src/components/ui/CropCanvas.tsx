import Cropper from 'react-easy-crop';
import type { Area, Point } from 'react-easy-crop';

export interface CropCanvasProps {
  image: string;
  crop: Point;
  zoom: number;
  aspect: number;
  cropShape: 'round' | 'rect';
  onCropChange: (crop: Point) => void;
  onZoomChange: (zoom: number) => void;
  onCropComplete: (area: Area, pixels: Area) => void;
}

/** The interactive part of `ImageCropModal`, in its own chunk: few sessions ever crop an image. */
export function CropCanvas(props: CropCanvasProps) {
  return <Cropper {...props} showGrid={false} />;
}
