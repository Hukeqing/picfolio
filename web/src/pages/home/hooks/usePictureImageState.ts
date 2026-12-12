import { useCallback, useRef, useState } from 'react'

export const usePictureImageState = () => {
  const [loadedImageIds, setLoadedImageIds] = useState<Record<number, boolean>>({})
  const [failedImageIds, setFailedImageIds] = useState<Record<number, boolean>>({})
  const loadedImageIdsRef = useRef<Record<number, boolean>>({})
  const failedImageIdsRef = useRef<Record<number, boolean>>({})

  const handleImageRef = useCallback(
    (id: number) => (node: HTMLImageElement | null) => {
      if (!node || !node.complete) return
      if (node.naturalWidth === 0 && !failedImageIdsRef.current[id]) {
        failedImageIdsRef.current = { ...failedImageIdsRef.current, [id]: true }
        setFailedImageIds((prev) => (prev[id] ? prev : { ...prev, [id]: true }))
      }
      if (!loadedImageIdsRef.current[id]) {
        loadedImageIdsRef.current = { ...loadedImageIdsRef.current, [id]: true }
        setLoadedImageIds((prev) => (prev[id] ? prev : { ...prev, [id]: true }))
      }
    },
    []
  )

  const markImageLoaded = useCallback((id: number) => {
    loadedImageIdsRef.current = { ...loadedImageIdsRef.current, [id]: true }
    setLoadedImageIds((prev) => (prev[id] ? prev : { ...prev, [id]: true }))
  }, [])

  const markImageFailed = useCallback((id: number) => {
    failedImageIdsRef.current = { ...failedImageIdsRef.current, [id]: true }
    setFailedImageIds((prev) => (prev[id] ? prev : { ...prev, [id]: true }))
    loadedImageIdsRef.current = { ...loadedImageIdsRef.current, [id]: true }
    setLoadedImageIds((prev) => (prev[id] ? prev : { ...prev, [id]: true }))
  }, [])

  const resetImageState = useCallback(() => {
    loadedImageIdsRef.current = {}
    failedImageIdsRef.current = {}
    setLoadedImageIds({})
    setFailedImageIds({})
  }, [])

  return { loadedImageIds, failedImageIds, handleImageRef, markImageLoaded, markImageFailed, resetImageState }
}
